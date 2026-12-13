//! # Veloci
//!
//! A lightweight, zero-dependency, multi-threaded HTTP toolkit for Rust.
//!
//! ## Example
//! ```no_run
//! use veloci::{Veloci, Response};
//!
//! fn main() -> std::io::Result<()> {
//!     let mut app = Veloci::new();
//!
//!     app.get("/", |_| Response::text("Hello from Veloci"));
//!     app.get("/users/:id", |req| {
//!         let id = req.param("id").unwrap_or("unknown");
//!         Response::json(format!(r#"{{"id":"{}"}}"#, id))
//!     });
//!
//!     app.listen("127.0.0.1:8080")
//! }
//! ```

pub mod http;
pub mod pool;
pub mod router;

pub use http::{Method, Request, Response};
pub use pool::ThreadPool;
pub use router::Router;

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;

pub struct Veloci {
    router: Router,
    workers: usize,
    max_body_bytes: usize,
}

impl Default for Veloci {
    fn default() -> Self {
        Self::new()
    }
}

impl Veloci {
    pub fn new() -> Self {
        let workers = std::thread::available_parallelism()
            .map(|n| n.get() * 2)
            .unwrap_or(8);

        Self {
            router: Router::new(),
            workers,
            max_body_bytes: 1024 * 1024, // 1 MB default
        }
    }

    pub fn workers(mut self, count: usize) -> Self {
        self.workers = count.max(1);
        self
    }

    pub fn max_body_size(mut self, bytes: usize) -> Self {
        self.max_body_bytes = bytes;
        self
    }

    pub fn get<F>(&mut self, path: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.router.get(path, handler);
    }

    pub fn post<F>(&mut self, path: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.router.post(path, handler);
    }

    pub fn put<F>(&mut self, path: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.router.put(path, handler);
    }

    pub fn delete<F>(&mut self, path: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.router.delete(path, handler);
    }

    pub fn listen<A: ToSocketAddrs>(self, addr: A) -> io::Result<()> {
        let listener = TcpListener::bind(addr)?;
        let pool = ThreadPool::new(self.workers);
        let router = Arc::new(self.router);
        let max_bytes = self.max_body_bytes;

        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let router = Arc::clone(&router);
                    pool.execute(move || {
                        handle_connection(stream, &router, max_bytes);
                    });
                }
                Err(_) => continue,
            }
        }

        Ok(())
    }
}

fn handle_connection(mut stream: TcpStream, router: &Router, max_bytes: usize) {
    let mut buffer = vec![0u8; max_bytes];
    let bytes_read = match stream.read(&mut buffer) {
        Ok(0) | Err(_) => return,
        Ok(n) => n,
    };

    let raw = match std::str::from_utf8(&buffer[..bytes_read]) {
        Ok(s) => s,
        Err(_) => {
            let _ = stream.write_all(&Response::new(400, "Invalid UTF-8").into_bytes());
            return;
        }
    };

    let response = match Request::parse(raw) {
        Ok(mut req) => router.dispatch(&mut req),
        Err(msg) => Response::new(400, msg),
    };

    let _ = stream.write_all(&response.into_bytes());
    let _ = stream.flush();
}