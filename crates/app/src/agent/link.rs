//! The local channel between `navi mcp` and the browser that runs on the
//! same profile: a named pipe on Windows, open to the user's account
//! alone and to no other machine; a Unix socket in the profile, which only
//! the user may open, elsewhere.
//!
//! What crosses it is JSON, a message a line, each side in turn: the
//! client says hello with the profile's secret, kept in the profile where
//! only the user reads it, and is welcomed or refused; then it asks a
//! call of a tool and waits for its result, one at a time.

use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
};

/// The file of the profile that holds the secret.
const SECRET_FILE: &str = "agent.key";
/// The longest line read: a picture of a page, in base64, fits many times.
const LINE_AT_MOST: u64 = 64 * 1024 * 1024;

/// Where the browser of a profile listens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint(pub PathBuf);

impl Endpoint {
    /// The place for the profile in `directory`.
    pub fn of(directory: &Path) -> Self {
        #[cfg(windows)]
        {
            // One pipe for each profile: named after its folder, which is
            // the same however it is written.
            let folder = directory.to_string_lossy().to_lowercase();
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for byte in folder.trim_end_matches(['\\', '/']).bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
            Self(PathBuf::from(format!(r"\\.\pipe\navi-agent-{hash:016x}")))
        }
        #[cfg(not(windows))]
        {
            Self(directory.join("agent.sock"))
        }
    }
}

/// The secret of the profile in `directory`, made the first time.
pub fn secret(directory: &Path) -> io::Result<String> {
    if let Some(secret) = read_secret(directory) {
        return Ok(secret);
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    let secret: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = directory.join(SECRET_FILE);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(&path)?.write_all(secret.as_bytes())?;
    Ok(secret)
}

/// The secret of the profile in `directory`, if it has one.
pub fn read_secret(directory: &Path) -> Option<String> {
    let secret = std::fs::read_to_string(directory.join(SECRET_FILE)).ok()?;
    let secret = secret.trim();
    (secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| secret.to_string())
}

/// Whether `given` is `secret`, compared in a time that does not tell
/// where they differ.
pub fn same_secret(given: &str, secret: &str) -> bool {
    given.len() == secret.len()
        && given
            .bytes()
            .zip(secret.bytes())
            .fold(0u8, |differ, (a, b)| differ | (a ^ b))
            == 0
}

/// One end of a connection, read a line at a time.
pub struct Stream {
    reader: BufReader<Box<dyn Read + Send>>,
    writer: Box<dyn Write + Send>,
}

impl Stream {
    fn new(reader: Box<dyn Read + Send>, writer: Box<dyn Write + Send>) -> Self {
        Self {
            reader: BufReader::new(reader),
            writer,
        }
    }

    /// The next message, `None` once the other end is gone.
    pub fn read(&mut self) -> io::Result<Option<Value>> {
        let mut line = Vec::new();
        let read = (&mut self.reader)
            .take(LINE_AT_MOST)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(None);
        }
        if line.last() != Some(&b'\n') && read as u64 >= LINE_AT_MOST {
            return Err(io::Error::other("a message is too long"));
        }
        serde_json::from_slice(&line)
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    pub fn write(&mut self, message: &Value) -> io::Result<()> {
        let mut line = message.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        self.writer.flush()
    }
}

/// The hello of a client: the secret, who it is, and for the chat inside
/// the browser, the token the browser gave the chat it started.
pub fn hello(secret: &str, client: &super::mcp::Client, chat: Option<&str>) -> Value {
    let mut hello = json!({ "hello": { "secret": secret, "client": { "name": client.name, "version": client.version } } });
    if let Some(chat) = chat {
        hello["hello"]["chat"] = json!(chat);
    }
    hello
}

/// Connects to the browser listening at `endpoint`. `NotFound` when none
/// listens there.
pub fn connect(endpoint: &Endpoint) -> io::Result<Stream> {
    #[cfg(windows)]
    {
        const PIPE_BUSY: i32 = 231;
        let mut tries = 0;
        loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&endpoint.0)
            {
                Ok(file) => {
                    let reader = file.try_clone()?;
                    return Ok(Stream::new(Box::new(reader), Box::new(file)));
                }
                // Every instance is taken for a moment: the browser makes
                // the next one as it hands this one over.
                Err(error) if error.raw_os_error() == Some(PIPE_BUSY) && tries < 50 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(error) => return Err(error),
            }
        }
    }
    #[cfg(unix)]
    {
        let stream = std::os::unix::net::UnixStream::connect(&endpoint.0)?;
        let reader = stream.try_clone()?;
        Ok(Stream::new(Box::new(reader), Box::new(stream)))
    }
}

/// Cuts a connection the browser accepted, from another thread: what
/// waits on it stops waiting.
pub struct Cut(platform::Cut);

impl Cut {
    pub fn cut(&self) {
        self.0.cut();
    }
}

/// Listens at an endpoint until dropped, handing each connection to a
/// thread of its own.
pub struct Listener {
    endpoint: Endpoint,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Listener {
    /// Listens at `endpoint`, giving each connection to `serve`, on its own
    /// thread, with what cuts it.
    pub fn start(
        endpoint: Endpoint,
        serve: impl Fn(Stream, Cut) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        platform::listen(&endpoint, stop.clone(), std::sync::Arc::new(serve))?;
        Ok(Self { endpoint, stop })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        // The listening thread waits for a connection: one wakes it, and it
        // sees it is to stop.
        let _ = connect(&self.endpoint);
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.endpoint.0);
    }
}

type Serve = std::sync::Arc<dyn Fn(Stream, Cut) + Send + Sync>;

#[cfg(windows)]
mod platform {
    use super::{Endpoint, Serve, Stream};
    use std::{
        ffi::c_void,
        fs::File,
        io::{self, Read, Write},
        os::windows::{
            ffi::OsStrExt as _,
            io::{FromRawHandle as _, RawHandle},
        },
        ptr,
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        thread,
        time::Duration,
    };
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_PIPE_CONNECTED,
            GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
        },
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SDDL_REVISION_1,
            },
            GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY,
            TOKEN_USER, TokenUser,
        },
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
        System::{
            IO::CancelIoEx,
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
            },
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };

    /// What a connection's thread and what cuts it know of each other.
    #[derive(Default)]
    struct Line {
        /// Nothing more is read or written.
        cut: AtomicBool,
        /// The reads and writes under way.
        under_way: AtomicUsize,
    }

    /// The browser's end of a connection, read or written until it is cut.
    struct End {
        file: File,
        line: Arc<Line>,
    }

    impl End {
        /// Reads or writes, unless the connection is cut. It is said to be
        /// under way before the cut is looked at: whoever cuts either sees
        /// it, or is seen.
        fn unless_cut<T>(
            &mut self,
            work: impl FnOnce(&mut File) -> io::Result<T>,
        ) -> io::Result<T> {
            self.line.under_way.fetch_add(1, Ordering::SeqCst);
            let result = if self.line.cut.load(Ordering::SeqCst) {
                Err(io::ErrorKind::BrokenPipe.into())
            } else {
                work(&mut self.file)
            };
            self.line.under_way.fetch_sub(1, Ordering::SeqCst);
            result
        }
    }

    impl Read for End {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.unless_cut(|file| file.read(buffer))
        }
    }

    impl Write for End {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.unless_cut(|file| file.write(bytes))
        }

        fn flush(&mut self) -> io::Result<()> {
            self.unless_cut(|file| file.flush())
        }
    }

    /// How often, and how many times, a read under way is told to give up.
    const GIVE_UP_EVERY: Duration = Duration::from_millis(1);
    const GIVE_UP_TIMES: u32 = 1000;

    /// What cuts a connection: a handle of its own to the pipe, which
    /// stays open however the connection ends.
    pub struct Cut {
        pipe: isize,
        line: Arc<Line>,
    }

    impl Cut {
        /// Holds another handle to `pipe`.
        fn of(pipe: HANDLE, line: Arc<Line>) -> Option<Self> {
            let mut copy: HANDLE = ptr::null_mut();
            // SAFETY: the pipe is open; the copy is this Cut's, closed when
            // it is dropped.
            let copied = unsafe {
                DuplicateHandle(
                    GetCurrentProcess(),
                    pipe,
                    GetCurrentProcess(),
                    &mut copy,
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS,
                )
            };
            (copied != 0).then_some(Self {
                pipe: copy as isize,
                line,
            })
        }

        /// The system does one thing at a time on such a pipe: asked to
        /// disconnect it while a read waits on it, it would wait for that
        /// read, which only the client could end, and the browser with it.
        /// So what is under way gives up first, and nothing more begins.
        pub fn cut(&self) {
            self.line.cut.store(true, Ordering::SeqCst);
            for _ in 0..GIVE_UP_TIMES {
                if self.line.under_way.load(Ordering::SeqCst) == 0 {
                    // SAFETY: the handle is this Cut's, open until it is
                    // dropped. The client's end breaks at once.
                    unsafe { DisconnectNamedPipe(self.pipe as HANDLE) };
                    return;
                }
                // Asked again each time: one said to be under way may not
                // have reached the system yet.
                // SAFETY: as above.
                unsafe { CancelIoEx(self.pipe as HANDLE, ptr::null()) };
                thread::sleep(GIVE_UP_EVERY);
            }
            log::error!("a connection of an AI tool could not be cut");
        }
    }

    impl Drop for Cut {
        fn drop(&mut self) {
            // SAFETY: the handle is this Cut's.
            unsafe {
                CloseHandle(self.pipe as HANDLE);
            }
        }
    }

    /// The security of the pipe in the system's words: full access for the
    /// user that runs the browser, and for no one else.
    fn user_only() -> io::Result<String> {
        // SAFETY: plain queries of the process's own token, with buffers
        // of the size the system asks for.
        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut size = 0u32;
            GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut size);
            let mut buffer = vec![0u8; size as usize];
            let read = GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            );
            CloseHandle(token);
            if read == 0 {
                return Err(io::Error::last_os_error());
            }
            let user = &*(buffer.as_ptr().cast::<TOKEN_USER>());
            let mut text: *mut u16 = ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut length = 0;
            while *text.add(length) != 0 {
                length += 1;
            }
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            LocalFree(text.cast());
            Ok(format!("D:P(A;;GA;;;{sid})"))
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Makes an instance of the pipe, the first one with `first`.
    fn instance(name: &[u16], descriptor: PSECURITY_DESCRIPTOR, first: bool) -> io::Result<HANDLE> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        // SAFETY: the name ends with a nul, the attributes live through the
        // call.
        let pipe = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX
                    | if first {
                        FILE_FLAG_FIRST_PIPE_INSTANCE
                    } else {
                        0
                    },
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                &attributes,
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(pipe)
    }

    /// The descriptor, kept for as long as the pipe is listened at.
    struct Descriptor(PSECURITY_DESCRIPTOR);

    // SAFETY: the descriptor is only read once made, and freed once.
    unsafe impl Send for Descriptor {}

    impl Drop for Descriptor {
        fn drop(&mut self) {
            // SAFETY: made by the system with LocalAlloc.
            unsafe {
                LocalFree(self.0.cast::<c_void>());
            }
        }
    }

    pub fn listen(endpoint: &Endpoint, stop: Arc<AtomicBool>, serve: Serve) -> io::Result<()> {
        let sddl = wide(&user_only()?);
        let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the text ends with a nul; the system allocates the
        // descriptor, freed by `Descriptor`.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                ptr::null_mut(),
            )
        };
        if made == 0 {
            return Err(io::Error::last_os_error());
        }
        let descriptor = Descriptor(descriptor);
        let name = wide(&endpoint.0.to_string_lossy());
        // The first instance is made here: another program holding the
        // name already is an error to see now, not on the thread.
        let first = instance(&name, descriptor.0, true)?;
        let first = first as isize;
        std::thread::Builder::new()
            .name("agent-listener".into())
            .spawn(move || {
                let descriptor = descriptor;
                let mut pipe = first as HANDLE;
                loop {
                    // SAFETY: a pipe made above, waited on by this thread.
                    let connected = unsafe { ConnectNamedPipe(pipe, ptr::null_mut()) } != 0
                        || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                    if stop.load(Ordering::SeqCst) {
                        // SAFETY: the pipe is this thread's.
                        unsafe { CloseHandle(pipe) };
                        break;
                    }
                    if connected {
                        let handle = pipe as isize;
                        let serve = serve.clone();
                        let _ = std::thread::Builder::new()
                            .name("agent-connection".into())
                            .spawn(move || {
                                // SAFETY: the handle is this thread's from now
                                // on, closed with the file.
                                let file = unsafe { File::from_raw_handle(handle as RawHandle) };
                                let Ok(reader) = file.try_clone() else { return };
                                let line = Arc::new(Line::default());
                                let Some(cut) = Cut::of(handle as HANDLE, line.clone()) else {
                                    return;
                                };
                                let end = |file| {
                                    let line = line.clone();
                                    Box::new(End { file, line })
                                };
                                serve(Stream::new(end(reader), end(file)), super::Cut(cut));
                            });
                    } else {
                        // SAFETY: the pipe is this thread's.
                        unsafe { CloseHandle(pipe) };
                    }
                    match instance(&name, descriptor.0, false) {
                        Ok(next) => pipe = next,
                        Err(error) => {
                            log::error!("the agents' pipe could not be made again: {error}");
                            break;
                        }
                    }
                }
            })?;
        Ok(())
    }
}

#[cfg(unix)]
mod platform {
    use super::{Endpoint, Serve, Stream};
    use std::{
        io,
        os::unix::{fs::PermissionsExt as _, net::UnixListener},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    pub struct Cut(std::os::unix::net::UnixStream);

    impl Cut {
        pub fn cut(&self) {
            let _ = self.0.shutdown(std::net::Shutdown::Both);
        }
    }

    pub fn listen(endpoint: &Endpoint, stop: Arc<AtomicBool>, serve: Serve) -> io::Result<()> {
        // A socket left by a browser that ended badly is in the way.
        let _ = std::fs::remove_file(&endpoint.0);
        let listener = UnixListener::bind(&endpoint.0)?;
        std::fs::set_permissions(&endpoint.0, std::fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new()
            .name("agent-listener".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let serve = serve.clone();
                    let _ = std::thread::Builder::new()
                        .name("agent-connection".into())
                        .spawn(move || {
                            let (Ok(reader), Ok(cutter)) = (stream.try_clone(), stream.try_clone())
                            else {
                                return;
                            };
                            serve(
                                Stream::new(Box::new(reader), Box::new(stream)),
                                super::Cut(Cut(cutter)),
                            );
                        });
                }
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_secret_is_made_once_and_compared_whole() {
        let profile = tempfile::tempdir().expect("a folder");
        assert_eq!(read_secret(profile.path()), None);
        let made = secret(profile.path()).expect("a secret");
        assert_eq!(made.len(), 64);
        assert_eq!(secret(profile.path()).expect("the same"), made);
        assert!(same_secret(&made, &made));
        assert!(!same_secret(&made[..63], &made));
        assert!(!same_secret(&"0".repeat(64), &made) || made == "0".repeat(64));
    }

    #[test]
    fn each_profile_has_its_own_endpoint() {
        let one = Endpoint::of(Path::new("C:/a/profile"));
        assert_eq!(one, Endpoint::of(Path::new("C:/a/profile")));
        assert_ne!(one, Endpoint::of(Path::new("C:/b/profile")));
    }

    #[test]
    fn messages_cross_the_channel_both_ways() {
        let profile = tempfile::tempdir().expect("a folder");
        let endpoint = Endpoint::of(profile.path());
        let (heard, hear) = mpsc::channel();
        let listener = Listener::start(endpoint.clone(), move |mut stream, _| {
            while let Ok(Some(message)) = stream.read() {
                let _ = heard.send(message.clone());
                let _ = stream.write(&json!({ "echo": message }));
            }
        })
        .expect("listening");
        let mut stream = connect(&endpoint).expect("connected");
        stream.write(&json!({ "hello": 1 })).expect("written");
        assert_eq!(
            stream.read().expect("read"),
            Some(json!({ "echo": { "hello": 1 } }))
        );
        assert_eq!(hear.recv().expect("heard"), json!({ "hello": 1 }));
        drop(stream);
        drop(listener);
        // Once it stops, nothing listens there.
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(connect(&endpoint).is_err());
    }

    #[test]
    fn a_connection_that_waits_for_its_client_is_cut_at_once() {
        const LONG: std::time::Duration = std::time::Duration::from_secs(10);
        let profile = tempfile::tempdir().expect("a folder");
        let endpoint = Endpoint::of(profile.path());
        let (given, cuts) = mpsc::channel();
        let (over, ended) = mpsc::channel();
        let _listener = Listener::start(endpoint.clone(), move |mut stream, cut| {
            let _ = given.send(cut);
            while let Ok(Some(_)) = stream.read() {}
            let _ = over.send(());
        })
        .expect("listening");
        let mut client = connect(&endpoint).expect("connected");
        let cut = cuts.recv_timeout(LONG).expect("a connection");
        // The browser's end is in the middle of a read by now.
        std::thread::sleep(std::time::Duration::from_millis(100));
        let (done, was_cut) = mpsc::channel();
        std::thread::spawn(move || {
            cut.cut();
            let _ = done.send(());
        });
        was_cut
            .recv_timeout(LONG)
            .expect("cutting does not wait for the client");
        ended.recv_timeout(LONG).expect("the read gave up");
        assert!(!matches!(client.read(), Ok(Some(_))));
    }
}
