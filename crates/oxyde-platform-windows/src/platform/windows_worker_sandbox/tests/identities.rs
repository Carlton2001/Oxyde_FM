use super::super::super::windows_process_launch::native_probe;
use super::super::{Profile, Worker, OWN_RESERVE};
use super::*;
use std::collections::HashSet;
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Barrier;

fn reserve() -> &'static Reserve {
    Box::leak(Box::new(Reserve::new()))
}

fn register(reserve: &'static Reserve) -> Identity {
    reserve.register(|_| Ok(())).unwrap().0
}

/// Its worker has ended, or never started, and its profile is gone.
fn end(mut identity: Identity) {
    identity.registered = false;
}

#[test]
fn one_that_ended_is_used_again_and_one_in_use_never() {
    let reserve = reserve();
    let first = register(reserve);
    let second = register(reserve);
    assert_ne!(first.id, second.id);
    let id = first.id;
    end(first);
    let again = register(reserve);
    assert_eq!(again.id, id);
    assert_ne!(register(reserve).id, id);
}

#[test]
fn one_that_something_may_be_left_of_is_given_up() {
    let reserve = reserve();
    // Its profile could not be removed.
    drop(register(reserve));
    assert!(reserve.free().is_empty());
    // Its process has not been seen to end.
    let mut identity = register(reserve);
    (identity.registered, identity.running) = (false, true);
    drop(identity);
    assert!(reserve.free().is_empty());
}

#[test]
fn one_whose_profile_is_still_there_is_given_up_for_a_new_one() {
    let reserve = reserve();
    end(register(reserve));
    let known = reserve.free()[0];
    let mut asked = Vec::new();
    let (identity, ()) = reserve
        .register(|moniker| {
            asked.push(moniker.to_owned());
            match asked.len() {
                1 => Err(ERROR_ALREADY_EXISTS.to_hresult().into()),
                _ => Ok(()),
            }
        })
        .unwrap();
    assert_eq!(asked[0], format!("Oxyde.Archive.{known}"));
    assert_eq!(asked[1..], [identity.moniker()]);
    assert_ne!(identity.id, known);
    end(identity);
    assert!(!reserve.free().contains(&known));

    // Refused twice, or for another reason: told, and nothing is kept.
    let mut calls = 0;
    let refused = reserve.register(|_| -> windows::core::Result<()> {
        calls += 1;
        Err(ERROR_ALREADY_EXISTS.to_hresult().into())
    });
    assert!(refused.is_err());
    assert_eq!((calls, reserve.free().len()), (2, 0));
}

#[test]
fn no_two_workers_alive_share_one_and_no_more_are_made_than_were_alive() {
    const WORKERS: usize = 32;
    let reserve = reserve();
    let used = Mutex::new(HashSet::new());
    let made = Mutex::new(HashSet::new());
    let (alive, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let start = Barrier::new(WORKERS);
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                start.wait();
                for _ in 0..500 {
                    let now = alive.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    let identity = register(reserve);
                    assert!(used.lock().unwrap().insert(identity.id), "shared");
                    made.lock().unwrap().insert(identity.id);
                    std::thread::yield_now();
                    used.lock().unwrap().remove(&identity.id);
                    end(identity);
                    alive.fetch_sub(1, Ordering::SeqCst);
                }
            });
        }
    });
    let made = made.into_inner().unwrap();
    assert!(made.len() <= most.into_inner());
    assert_eq!(reserve.free().iter().copied().collect::<HashSet<_>>(), made);
    assert_eq!(reserve.free().len(), made.len());
}

fn folder(identity: &Identity) -> std::path::PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").unwrap();
    let packages = std::path::Path::new(&local).join("Packages");
    packages.join(identity.moniker())
}

#[test]
fn windows_registers_a_profile_again_right_after_its_removal() {
    let reserve = reserve();
    OWN_RESERVE.set(Some(reserve));
    let mut used = HashSet::new();
    for _ in 0..20 {
        let mut profile = Profile::create().unwrap();
        assert!(folder(&profile.identity).exists());
        profile.remove_before_execution().unwrap();
        assert!(!folder(&profile.identity).exists());
        used.insert(profile.identity.id);
    }
    assert_eq!(used.len(), 1);
    // Cancelled before its removal: `Drop` removes it.
    drop(Profile::create().unwrap());
    assert_eq!(*reserve.free(), Vec::from_iter(used));
    OWN_RESERVE.set(None);
}

/// Real workers, each with an identity Windows accepts.
#[test]
fn workers_in_a_row_use_one_identity_and_those_alive_at_once_their_own() {
    let reserve = reserve();
    OWN_RESERVE.set(Some(reserve));
    let start = || {
        let command = native_probe::command("success");
        let (worker, mut output, input) = Worker::start_duplex(command, 512 * 1024 * 1024).unwrap();
        let mut answer = Vec::new();
        output.read_to_end(&mut answer).unwrap();
        assert_eq!(answer, [1]);
        drop(input);
        worker
    };
    let mut used = HashSet::new();
    for _ in 0..30 {
        let worker = start();
        let identity = &worker.profile.as_ref().unwrap().identity;
        assert!(!folder(identity).exists());
        used.insert(identity.id);
    }
    assert_eq!(used.len(), 1);
    let together = [(); 4].map(|()| start());
    let ids = together.each_ref().map(|worker| {
        let identity = &worker.profile.as_ref().unwrap().identity;
        identity.id
    });
    assert_eq!(HashSet::from(ids).len(), 4);
    assert!(ids.iter().any(|id| used.contains(id)));
    drop(together);
    assert_eq!(reserve.free().len(), 4);
    OWN_RESERVE.set(None);
}
