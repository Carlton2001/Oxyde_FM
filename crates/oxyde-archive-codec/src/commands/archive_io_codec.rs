use oxyde_archive_protocol::utils::{
    archive_io_protocol::{invalid, Frame, Message},
    archive_io_stream::{Connection, Exchange},
};
use std::io;

pub fn request<T: Exchange>(connection: &Connection<T>, frame: Frame) -> io::Result<Frame> {
    connection.lock().map_err(|_| invalid())?.exchange(frame)
}
pub fn notify<T: Exchange>(connection: &Connection<T>, frame: Frame) -> io::Result<()> {
    let reply = request(connection, frame)?;
    if reply
        != Frame::new(Message::Ack {
            pause: false,
            turbo: false,
        })
    {
        return Err(invalid());
    }
    Ok(())
}

pub mod zip_time;
