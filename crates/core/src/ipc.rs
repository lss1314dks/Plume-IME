use super::*;
use windows::{core::*,Win32::{Foundation::*,Storage::FileSystem::*,System::{IO::*,Pipes::*,RemoteDesktop::ProcessIdToSessionId,Threading::*}}};
use std::{
    cell::RefCell,
    sync::{Arc, OnceLock, atomic::{AtomicUsize, Ordering}},
};
const LIMIT:usize=32768;
const MAX_CONNS:usize=64;
fn name()->&'static HSTRING{
    static NAME:OnceLock<HSTRING>=OnceLock::new();
    NAME.get_or_init(||{
        let mut sid=0;
        unsafe{let _=ProcessIdToSessionId(std::process::id(),&mut sid);}
        HSTRING::from(format!(r"\\.\pipe\SuyanIME-89d31d3e-v1-{sid}"))
    })
}
struct Owned(HANDLE);
impl Drop for Owned{fn drop(&mut self){unsafe{let _=CloseHandle(self.0);}}}
pub fn timeout_ms(action:&Action)->u32{
    match action {
        Action::Reload|Action::ReloadSettings=>5000,
        Action::Focus(_)|Action::FocusControl(_)=>500,
        _=>80,
    }
}
pub fn broker_timeout(action:&Action)->std::time::Duration{
    std::time::Duration::from_millis(match action {
        Action::Reload|Action::ReloadSettings=>5000,
        Action::Focus(_)|Action::FocusControl(_)=>600,
        _=>100,
    })
}
fn encode(v:&impl Serialize)->Option<Vec<u8>> {
    let mut bytes=Vec::with_capacity(128);
    bytes.extend_from_slice(&[1,0,0,0]);
    serde_json::to_writer(&mut bytes,v).ok()?;
    let n=u16::try_from(bytes.len()).ok()?;
    bytes[2..4].copy_from_slice(&n.to_le_bytes());
    (bytes.len()<=LIMIT).then_some(bytes)
}
fn decode<T:serde::de::DeserializeOwned>(b:&[u8])->Option<T>{
    if b.len()<4||b[..2]!=[1,0]||u16::from_le_bytes([b[2],b[3]]) as usize!=b.len(){return None;}
    serde_json::from_slice(&b[4..]).ok()
}
// Successful replies stay byte-compatible with the v1 protocol. An old TIP
// cannot deserialize a rejection as a successful (empty) Frame. A missing or
// late reply is *not* a rejection: the broker could already have applied it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplyError {
    UnknownSession,
}
pub type Reply = std::result::Result<Frame, ReplyError>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rejection {
    serial: u32,
    error: ReplyError,
}

fn encode_reply(serial: u32, reply: Reply) -> Option<Vec<u8>> {
    match reply {
        Ok(frame) => encode(&frame),
        Err(error) => encode(&Rejection { serial, error }),
    }
}

fn decode_reply(serial: u32, bytes: &[u8]) -> Option<Reply> {
    if let Some(frame) = decode::<Frame>(bytes) {
        return (frame.serial == serial).then_some(Ok(frame));
    }
    let rejection = decode::<Rejection>(bytes)?;
    (rejection.serial == serial).then_some(Err(rejection.error))
}

struct ClientConn {
    pipe: Owned,
    event: Owned,
    reply: Vec<u8>,
}

enum CallErr {
    Disconnected,
    Failed,
}

impl ClientConn {
    fn connect() -> Option<Self> {
        unsafe {
            let open = || CreateFileW(
                name(),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            );
            let mut pipe_handle = None;
            for attempt in 0..4 {
                match open() {
                    Ok(h) => { pipe_handle = Some(Owned(h)); break; }
                    Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && attempt < 3 => {
                        let _ = WaitNamedPipeW(name(), 15);
                    }
                    Err(e) => {
                        if std::env::var_os("SUYAN_DIAG").is_some() {
                            eprintln!("pipe open {:?}", e.code());
                        }
                        return None;
                    }
                }
            }
            let pipe = pipe_handle?;
            if !crate::peer::verify(pipe.0) { return None; }
            SetNamedPipeHandleState(pipe.0, Some(&PIPE_READMODE_MESSAGE), None, None).ok()?;
            let event = Owned(CreateEventW(None, true, false, None).ok()?);
            Some(Self { pipe, event, reply: vec![0u8; LIMIT] })
        }
    }

    fn transact(&mut self, req: &Request, packet: &[u8]) -> std::result::Result<Option<Reply>, CallErr> {
        unsafe {
            let _ = ResetEvent(self.event.0);
            let mut ov = OVERLAPPED { hEvent: self.event.0, ..Default::default() };
            let mut n = 0;
            let res = TransactNamedPipe(
                self.pipe.0,
                Some(packet.as_ptr().cast()),
                packet.len() as u32,
                Some(self.reply.as_mut_ptr().cast()),
                LIMIT as u32,
                &mut n,
                Some(&mut ov),
            );
            if let Err(e) = res {
                let code = e.code();
                if code == ERROR_BROKEN_PIPE.to_hresult()
                    || code == ERROR_PIPE_NOT_CONNECTED.to_hresult()
                    || code == ERROR_NO_DATA.to_hresult()
                {
                    return Err(CallErr::Disconnected);
                }
                if code != ERROR_IO_PENDING.to_hresult() {
                    return Err(CallErr::Failed);
                }
                let limit = timeout_ms(&req.action);
                if GetOverlappedResultEx(self.pipe.0, &ov, &mut n, limit, false).is_err() {
                    let last = GetLastError();
                    if last == ERROR_BROKEN_PIPE || last == ERROR_PIPE_NOT_CONNECTED || last == ERROR_NO_DATA {
                        return Err(CallErr::Disconnected);
                    }
                    if std::env::var_os("SUYAN_DIAG").is_some() {
                        eprintln!("pipe timeout {limit}");
                    }
                    let _ = CancelIoEx(self.pipe.0, Some(&ov));
                    let _ = GetOverlappedResult(self.pipe.0, &ov, &mut n, true);
                    return Err(CallErr::Failed);
                }
            }
            Ok(decode_reply(req.serial, self.reply.get(..n as usize).ok_or(CallErr::Failed)?))
        }
    }
}

thread_local! {
    static CLIENT: RefCell<Option<ClientConn>> = const { RefCell::new(None) };
}

pub fn call(req: &Request) -> Option<Frame> {
    call_checked(req)?.ok()
}

pub fn call_checked(req: &Request) -> Option<Reply> {
    let packet = encode(req)?;
    let is_shutdown = matches!(req.action, Action::Shutdown);
    CLIENT.with(|cell| {
        let mut slot = cell.borrow_mut();
        for attempt in 0..2 {
            let reused = slot.is_some();
            if slot.is_none() {
                *slot = ClientConn::connect();
            }
            let conn = slot.as_mut()?;
            match conn.transact(req, &packet) {
                Ok(reply) => {
                    if is_shutdown {
                        *slot = None;
                    }
                    return reply;
                }
                Err(CallErr::Disconnected) if reused && attempt == 0 => {
                    *slot = None;
                    continue;
                }
                Err(_) => {
                    *slot = None;
                    return None;
                }
            }
        }
        None
    })
}
pub fn control(action:Action)->bool{ call(&Request{session:0,serial:0,action}).is_some_and(|f|f.eaten) }

pub fn serve<F>(process: F) -> Result<()>
where
    F: Fn(Request) -> Option<Reply> + Send + Sync + 'static,
{
    let process = Arc::new(process);
    let active = Arc::new(AtomicUsize::new(0));
    unsafe {
        loop {
            let handle = CreateNamedPipeW(
                name(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                LIMIT as u32,
                LIMIT as u32,
                10,
                None,
            );
            if handle.is_invalid() { return Err(Error::from_thread()); }
            let p = Owned(handle);
            if let Err(e) = ConnectNamedPipe(p.0, None) {
                if e.code() != ERROR_PIPE_CONNECTED.to_hresult() { continue; }
            }
            if active.load(Ordering::Relaxed) >= MAX_CONNS {
                continue;
            }
            active.fetch_add(1, Ordering::Relaxed);
            let proc_fn = process.clone();
            let active_cnt = active.clone();
            let raw = p.0.0 as usize;
            std::mem::forget(p);
            std::thread::spawn(move || {
                struct Guard(Arc<AtomicUsize>);
                impl Drop for Guard {
                    fn drop(&mut self) { self.0.fetch_sub(1, Ordering::Relaxed); }
                }
                let _guard = Guard(active_cnt);
                let pipe = Owned(HANDLE(raw as *mut _));
                let mut pid = 0u32;
                if GetNamedPipeClientProcessId(pipe.0, &mut pid).is_err() {
                    return;
                }
                let mut buf = vec![0u8; LIMIT];
                loop {
                    let mut n = 0u32;
                    if ReadFile(pipe.0, Some(&mut buf), Some(&mut n), None).is_err() || n == 0 {
                        break;
                    }
                    let Some(req) = decode::<Request>(&buf[..n as usize]) else {
                        break;
                    };
                    let authorized = if req.session == 0 {
                        matches!(req.action, Action::Ping | Action::Reload | Action::ReloadSettings | Action::Shutdown)
                    } else {
                        req.session >> 32 == pid as u64
                    };
                    if !authorized {
                        break;
                    }
                    let serial = req.serial;
                    let is_shutdown = matches!(req.action, Action::Shutdown);
                    if let Some(out) = proc_fn(req).and_then(|reply| encode_reply(serial, reply)) {
                        let mut written = 0u32;
                        if WriteFile(pipe.0, Some(&out), Some(&mut written), None).is_err() {
                            break;
                        }
                        if is_shutdown {
                            let _ = FlushFileBuffers(pipe.0);
                            break;
                        }
                    } else {
                        break;
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_matching_rejection_can_authorize_recovery() {
        let bytes = encode_reply(7, Err(ReplyError::UnknownSession)).unwrap();
        assert!(matches!(decode_reply(7, &bytes), Some(Err(ReplyError::UnknownSession))));
        assert!(decode::<Frame>(&bytes).is_none()); // old TIP resets instead
        assert!(decode_reply(8, &bytes).is_none());
        assert!(decode_reply(7, &bytes[..bytes.len() - 1]).is_none());
        let malformed = encode(&serde_json::json!({
            "serial": 7, "error": "UnknownSession", "commit": "a"
        })).unwrap();
        assert!(decode_reply(7, &malformed).is_none());

        let frame = Frame { serial: 7, ..Frame::default() };
        let wire = encode(&frame).unwrap();
        assert_eq!(encode_reply(7, Ok(frame)).unwrap(), wire);
        assert!(matches!(decode_reply(7, &wire), Some(Ok(_))));
        assert!(decode_reply(8, &wire).is_none());
    }

    #[test] fn rejects_partial_and_incompatible_messages(){
        let mut b=encode(&Frame{commit:"你好".into(),..Frame::default()}).unwrap();
        assert_eq!(decode::<Frame>(&b).unwrap().commit,"你好");
        assert!(decode::<Frame>(&b[0..b.len()-1]).is_none());
        b[0]=2;assert!(decode::<Frame>(&b).is_none());
    }
    #[test] fn timeout_budgets_cover_focus_and_reload(){
        assert_eq!(timeout_ms(&Action::Reload), 5000);
        assert!(timeout_ms(&Action::Focus("app".into())) >= 500);
        assert_eq!(timeout_ms(&Action::Input(Key::Char('a'))), 80);
        assert!(broker_timeout(&Action::Focus("app".into())) >= std::time::Duration::from_millis(timeout_ms(&Action::Focus("app".into())) as u64));
        assert!(broker_timeout(&Action::Reload) >= std::time::Duration::from_millis(timeout_ms(&Action::Reload) as u64));
    }
}

