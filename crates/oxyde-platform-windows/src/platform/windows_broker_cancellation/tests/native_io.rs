use super::*;
use std::io::{Read, Write};
use windows::Win32::System::Pipes::CreatePipe;

#[test]
fn blocked_native_broker_read_is_cancelled_and_its_thread_can_read_again() {
    for deadline in [false, true] {
        let mut read = HANDLE::default();
        let mut write = HANDLE::default();
        unsafe { CreatePipe(&mut read, &mut write, None, 0) }.unwrap();
        let mut input = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(read.0) });
        let mut output = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(write.0) });
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let guard = watch(
                if deadline {
                    Duration::from_millis(100)
                } else {
                    Duration::from_secs(10)
                },
                flag,
                Default::default(),
            )
            .unwrap();
            sender.send(None).unwrap();
            let error = input.read_exact(&mut [0]).unwrap_err();
            drop(guard);
            sender.send(Some(error.raw_os_error())).unwrap();
            let mut byte = [0];
            input.read_exact(&mut byte).unwrap();
            byte
        });
        assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), None);
        if !deadline {
            cancel.store(true, Ordering::Release);
        }
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            Some(Some(995))
        );
        output.write_all(&[42]).unwrap();
        assert_eq!(thread.join().unwrap(), [42]);
    }
}

#[test]
fn nested_deadline_shares_one_monitor_honors_pause_and_leaves_outer_io_usable() {
    for paused in [false, true] {
        let mut read = HANDLE::default();
        let mut write = HANDLE::default();
        unsafe { CreatePipe(&mut read, &mut write, None, 0) }.unwrap();
        let mut input = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(read.0) });
        let mut output = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(write.0) });
        let pause = Arc::new(AtomicBool::new(paused));
        let inner_pause = pause.clone();
        let (sender, receiver) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let outer = watch(
                Duration::from_secs(10),
                Default::default(),
                Default::default(),
            )
            .unwrap();
            let inner = watch(
                Duration::from_millis(100),
                Default::default(),
                vec![inner_pause],
            )
            .unwrap();
            let outer_state = outer.state().downcast_ref::<Scope>().unwrap();
            let inner_state = inner.state().downcast_ref::<Scope>().unwrap();
            assert!(Arc::ptr_eq(&outer_state.monitor, &inner_state.monitor));
            sender.send(None).unwrap();
            let error = input.read_exact(&mut [0]).unwrap_err();
            drop(inner);
            sender.send(Some(error.raw_os_error())).unwrap();
            let mut byte = [0];
            input.read_exact(&mut byte).unwrap();
            drop(outer);
            byte
        });
        assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), None);
        if paused {
            std::thread::sleep(Duration::from_millis(200));
            assert!(matches!(
                receiver.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ));
            pause.store(false, Ordering::Release);
        }
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            Some(Some(995))
        );
        output.write_all(&[42]).unwrap();
        assert_eq!(thread.join().unwrap(), [42]);
    }
}

#[test]
fn suspended_cleanup_io_survives_a_stopping_scope_until_the_suspension_ends() {
    let mut read = HANDLE::default();
    let mut write = HANDLE::default();
    unsafe { CreatePipe(&mut read, &mut write, None, 0) }.unwrap();
    let mut input = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(read.0) });
    let mut output = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(write.0) });
    let (sender, receiver) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        // The scope is already stopping when the cleanup section begins.
        let guard = watch(
            Duration::from_secs(10),
            Arc::new(AtomicBool::new(true)),
            Default::default(),
        )
        .unwrap();
        let suspension = suspend();
        sender.send(None).unwrap();
        let mut byte = [0];
        input.read_exact(&mut byte).unwrap();
        drop(suspension);
        sender.send(Some(None)).unwrap();
        let error = input.read_exact(&mut [0]).unwrap_err();
        drop(guard);
        sender.send(Some(error.raw_os_error())).unwrap();
        input.read_exact(&mut byte).unwrap();
        byte
    });
    assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), None);
    // Many monitor rounds pass while the suspended read is blocked.
    std::thread::sleep(Duration::from_millis(200));
    output.write_all(&[7]).unwrap();
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
        Some(None)
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
        Some(Some(995))
    );
    output.write_all(&[42]).unwrap();
    assert_eq!(thread.join().unwrap(), [42]);
}

#[test]
fn helpers_share_the_scopes_of_their_thread_and_leave_them_with_their_guard() {
    let cancel = Arc::new(AtomicBool::new(false));
    let guard = watch(Duration::from_secs(10), cancel.clone(), Default::default()).unwrap();
    let watched = || {
        let scope = guard.state().downcast_ref::<Scope>().unwrap();
        scope.monitor.state.targets.lock().unwrap().len()
    };
    let shared = share();
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut outputs = Vec::new();
    let mut helpers = Vec::new();
    for _ in 0..3 {
        let mut read = HANDLE::default();
        let mut write = HANDLE::default();
        unsafe { CreatePipe(&mut read, &mut write, None, 0) }.unwrap();
        let mut input = std::fs::File::from(unsafe { OwnedHandle::from_raw_handle(read.0) });
        outputs.push(std::fs::File::from(unsafe {
            OwnedHandle::from_raw_handle(write.0)
        }));
        let (shared, sender) = (shared.clone(), sender.clone());
        helpers.push(std::thread::spawn(move || {
            let watched = shared.enter().unwrap();
            sender.send(None).unwrap();
            let error = input.read_exact(&mut [0]).unwrap_err();
            drop(watched);
            sender.send(Some(error.raw_os_error())).unwrap();
            let mut byte = [0];
            input.read_exact(&mut byte).unwrap();
            byte
        }));
    }
    for _ in 0..3 {
        assert_eq!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), None);
    }
    // One monitor for all of them.
    assert_eq!(watched(), 4);
    cancel.store(true, Ordering::Release);
    for _ in 0..3 {
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            Some(Some(995))
        );
    }
    assert_eq!(watched(), 1);
    // Still cancelled, the scope no longer reaches them.
    std::thread::sleep(Duration::from_millis(50));
    for output in &mut outputs {
        output.write_all(&[42]).unwrap();
    }
    for helper in helpers {
        assert_eq!(helper.join().unwrap(), [42]);
    }
    drop(guard);
    // Outside any scope, nothing is watched.
    drop(share().enter().unwrap());
}

/// Each preview opens its source in a scope of its own.
#[test]
fn a_finished_scope_does_not_wait_for_its_monitor() {
    let started = Instant::now();
    for _ in 0..50 {
        drop(
            watch(
                Duration::from_secs(10),
                Default::default(),
                Default::default(),
            )
            .unwrap(),
        );
    }
    // Waiting for the end of each pause took over 500 ms.
    assert!(started.elapsed() < Duration::from_millis(300));
}
