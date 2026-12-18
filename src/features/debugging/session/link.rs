//! Reaching an adapter: its process is started, and a link is opened over its standard streams
//! or over the socket it listens on.

use super::process::{self, Process};
use crate::features::debugging::{
    adapters::{self, Adapter, Connection},
    model::Stream,
};
use std::{
    io::{Read, Write},
    net::{Shutdown, TcpStream, ToSocketAddrs},
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

/// How long a started adapter is given to listen on its socket.
const LISTENING: Duration = Duration::from_secs(15);
/// How long an adapter that already listens is given to take a connection.
const CONNECTING: Duration = Duration::from_secs(3);

/// The two ways of a connection to an adapter.
pub struct Link {
    pub writer: Box<dyn Write + Send>,
    pub reader: Box<dyn Read + Send>,
    socket: Option<TcpStream>,
}

impl Link {
    fn socket(stream: TcpStream) -> std::io::Result<Self> {
        let _ = stream.set_nodelay(true);
        Ok(Self {
            writer: Box::new(stream.try_clone()?),
            reader: Box::new(stream.try_clone()?),
            socket: Some(stream),
        })
    }

    /// What closes the link from another thread; none over standard streams, which end with
    /// their process.
    pub fn closer(&self) -> Closer {
        Closer(self.socket.as_ref().and_then(|s| s.try_clone().ok()))
    }
}

pub struct Closer(Option<TcpStream>);

impl Closer {
    pub fn close(&self) {
        if let Some(socket) = &self.0 {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

/// An adapter that is reached: its process, when the session started one, and the first link.
pub struct Started {
    pub adapter: Adapter,
    pub process: Option<Process>,
    pub link: Link,
}

/// Starts the process of the adapter and opens the link. `log` is told what the adapter writes
/// beside the protocol, `output` what the program writes when it shares the streams of the
/// adapter (`adapters::output_on_stdio`); `cancel` gives up. The error is a message for the user.
pub fn start(
    adapter: Adapter,
    log: impl Fn(String) + Clone + Send + 'static,
    output: impl Fn(Stream, String) + Clone + Send + 'static,
    cancel: &AtomicBool,
) -> Result<Started, String> {
    let stdio = adapter.connection == Connection::Stdio;
    let mut process = None;
    let mut pipes = None;
    if let Some(program) = &adapter.program {
        let search = (adapter.env.iter())
            .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
            .map(|(_, value)| value.as_str());
        let mut command = process::command(program, search);
        command
            .args(&adapter.args)
            // cmd.exe, which runs the `.cmd` launchers, refuses a verbatim `\\?\` folder.
            .current_dir(crate::project::simplify(&adapter.cwd))
            .envs(adapter.env.iter().map(|(name, value)| (name, value)))
            .stdin(if stdio { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            trf!(
                "debugging.session.cannot_start",
                program = program.display(),
                error = error
            )
        })?;
        let program_output = !stdio && adapters::output_on_stdio(&adapter);
        if let Some(stderr) = child.stderr.take() {
            if program_output {
                let output = output.clone();
                process::pump(stderr, move |text| output(Stream::Stderr, text));
            } else {
                process::lines(stderr, log.clone());
            }
        }
        if stdio {
            pipes = child.stdin.take().zip(child.stdout.take());
        } else if let Some(stdout) = child.stdout.take() {
            if program_output {
                process::pump(stdout, move |text| output(Stream::Stdout, text));
            } else {
                process::lines(stdout, log);
            }
        }
        process = Some(Process::new(child));
    }
    let link = match &adapter.connection {
        Connection::Stdio => match pipes {
            Some((stdin, stdout)) => Ok(Link {
                writer: Box::new(stdin),
                reader: Box::new(stdout),
                socket: None,
            }),
            None => Err(tr!("debugging.session.no_program").to_string()),
        },
        Connection::Tcp { host, port } => {
            let wait = if process.is_some() {
                LISTENING
            } else {
                CONNECTING
            };
            connect(host, *port, wait, process.as_mut(), cancel)
        }
    };
    match link {
        Ok(link) => Ok(Started {
            adapter,
            process,
            link,
        }),
        Err(error) => {
            if let Some(mut process) = process {
                process.end();
                // What it wrote before it ended tells why: the time for it to be read.
                thread::sleep(Duration::from_millis(100));
            }
            Err(error)
        }
    }
}

/// Connects to the socket of an adapter, again and again for `wait` while its process lives:
/// an adapter that was just started does not listen yet.
pub fn connect(
    host: &str,
    port: u16,
    wait: Duration,
    mut process: Option<&mut Process>,
    cancel: &AtomicBool,
) -> Result<Link, String> {
    let until = Instant::now() + wait;
    loop {
        let addresses = (host, port).to_socket_addrs().into_iter().flatten();
        for address in addresses {
            if let Ok(stream) = TcpStream::connect_timeout(&address, Duration::from_millis(500))
                && let Ok(link) = Link::socket(stream)
            {
                return Ok(link);
            }
        }
        let gone = process.as_mut().is_some_and(|p| !p.running());
        if gone || cancel.load(Ordering::Relaxed) || Instant::now() >= until {
            return Err(trf!(
                "debugging.session.cannot_connect",
                address = format!("{host}:{port}")
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
}
