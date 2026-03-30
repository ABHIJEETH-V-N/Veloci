use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

/// Request is the incoming HTTP message converted into an easy Rust object.
///
/// What it stores:
/// - method: HTTP verb like GET/POST
/// - path: URL path without query
/// - headers: lowercase header map
/// - query: parsed query key/value pairs
/// - body: raw request body as text
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub query: HashMap<String, String>,
    pub body: String,
}

impl Request {
    /// Parse raw HTTP text into a Request.
    /// Returns None when input is not a valid HTTP request frame.
    pub fn parse(raw: &str) -> Option<Self> {
        let mut sections = raw.splitn(2, "\r\n\r\n");
        let head = sections.next()?;
        let body = sections.next().unwrap_or("").to_string();

        let mut lines = head.lines();
        let request_line = lines.next()?;
        let mut parts = request_line.split_whitespace();

        let method = parts.next()?.to_uppercase();
        let full_path = parts.next()?.to_string();
        let (path, query) = split_path_and_query(&full_path);

        let mut headers = HashMap::new();
        for line in lines {
            if let Some(pos) = line.find(':') {
                let key = line[..pos].trim().to_lowercase();
                let value = line[pos + 1..].trim().to_string();
                headers.insert(key, value);
            }
        }

        Some(Self {
            method,
            path,
            headers,
            query,
            body,
        })
    }

    /// Read one header value by key (case-insensitive).
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers.get(&key.to_lowercase()).map(String::as_str)
    }

    /// Read one query parameter by key.
    pub fn query_param(&self, key: &str) -> Option<&str> {
        self.query.get(key).map(String::as_str)
    }
}

/// Response is the outbound HTTP message built by route handlers.
///
/// It supports helper constructors for text/html/json and
/// custom headers through a fluent interface.
#[derive(Clone, Debug)]
pub struct Response {
    pub status_code: u16,
    pub content_type: String,
    pub body: String,
    pub headers: Vec<(String, String)>,
}

impl Response {
    /// Create a response with status, content type, and body.
    pub fn new(status_code: u16, content_type: &str, body: impl Into<String>) -> Self {
        Self {
            status_code,
            content_type: content_type.to_string(),
            body: body.into(),
            headers: Vec::new(),
        }
    }

    /// Shorthand for plain text responses.
    pub fn text(status_code: u16, body: impl Into<String>) -> Self {
        Self::new(status_code, "text/plain; charset=utf-8", body)
    }

    /// Shorthand for HTML responses.
    pub fn html(status_code: u16, body: impl Into<String>) -> Self {
        Self::new(status_code, "text/html; charset=utf-8", body)
    }

    /// Shorthand for JSON responses.
    pub fn json(status_code: u16, body: impl Into<String>) -> Self {
        Self::new(status_code, "application/json; charset=utf-8", body)
    }

    /// Attach one custom header and return the updated response.
    pub fn with_header(mut self, key: &str, value: &str) -> Self {
        self.headers.push((key.to_string(), value.to_string()));
        self
    }

    /// Convert this object into raw HTTP string format.
    fn to_http(&self) -> String {
        let mut raw = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n",
            self.status_code,
            status_text(self.status_code),
            self.content_type,
            self.body.len()
        );

        for (key, value) in &self.headers {
            raw.push_str(&format!("{}: {}\r\n", key, value));
        }

        raw.push_str("Connection: close\r\n\r\n");
        raw.push_str(&self.body);
        raw
    }
}

type Handler = Arc<dyn Fn(Request) -> Response + Send + Sync>;

/// RouteEntry is one method/path handler with live enable/disable state.
#[derive(Clone)]
struct RouteEntry {
    method: String,
    path: String,
    enabled: Arc<AtomicBool>,
    handler: Handler,
}

/// RouteInfo is a safe public view of registered routes for dashboards.
#[derive(Clone, Debug)]
pub struct RouteInfo {
    pub method: String,
    pub path: String,
    pub enabled: bool,
}

/// TrafficLog captures one incoming or outgoing request event.
#[derive(Clone, Debug)]
pub struct TrafficLog {
    pub timestamp_ms: u128,
    pub direction: String,
    pub method: String,
    pub path: String,
    pub status_code: Option<u16>,
}

/// ServerPlugin defines a detachable module that can register routes.
pub trait ServerPlugin {
    fn register(&self, server: &Server);
}

/// Server is the framework runtime that owns routes, logs, and socket listener.
///
/// Main responsibilities:
/// - register routes
/// - attach plugins
/// - start listener loop
/// - route requests and track traffic logs
#[derive(Clone)]
pub struct Server {
    pub ip: String,
    pub port: String,
    pub name: String,
    routes: Arc<Mutex<Vec<RouteEntry>>>,
    logs: Arc<Mutex<Vec<TrafficLog>>>,
}

impl Server {
    /// Build a new Server instance.
    pub fn new(ip: &str, port: &str, name: &str) -> Self {
        Self {
            ip: ip.to_string(),
            port: port.to_string(),
            name: name.to_string(),
            routes: Arc::new(Mutex::new(Vec::new())),
            logs: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Add one route handler for a method/path pair.
    pub fn register_route<F>(&self, method: &str, path: &str, handler: F)
    where
        F: Fn(Request) -> Response + Send + Sync + 'static,
    {
        let mut routes = self
            .routes
            .lock()
            .expect("route registry lock poisoned");

        routes.push(RouteEntry {
            method: method.to_uppercase(),
            path: path.to_string(),
            enabled: Arc::new(AtomicBool::new(true)),
            handler: Arc::new(handler),
        });
    }

    /// Attach a plugin that self-registers its own endpoints.
    pub fn attach_plugin<P: ServerPlugin>(&self, plugin: P) {
        plugin.register(self);
    }

    /// Return all registered routes with their enabled state.
    pub fn list_routes(&self) -> Vec<RouteInfo> {
        let routes = self
            .routes
            .lock()
            .expect("route registry lock poisoned");

        routes
            .iter()
            .map(|route| RouteInfo {
                method: route.method.clone(),
                path: route.path.clone(),
                enabled: route.enabled.load(Ordering::SeqCst),
            })
            .collect()
    }

    /// Enable or disable one endpoint at runtime.
    /// Returns false when the route is not found.
    pub fn set_route_enabled(&self, method: &str, path: &str, enabled: bool) -> bool {
        let method = method.to_uppercase();
        let routes = self
            .routes
            .lock()
            .expect("route registry lock poisoned");

        for route in routes.iter() {
            if route.method == method && route.path == path {
                route.enabled.store(enabled, Ordering::SeqCst);
                return true;
            }
        }

        false
    }

    /// Return the latest traffic entries up to the provided limit.
    pub fn recent_logs(&self, limit: usize) -> Vec<TrafficLog> {
        let logs = self.logs.lock().expect("traffic log lock poisoned");
        let start = logs.len().saturating_sub(limit);
        logs[start..].to_vec()
    }

    /// Start listening for TCP connections and dispatch requests.
    ///
    /// This uses an internal thread pool to reduce thread creation cost
    /// under higher concurrent load.
    pub fn run(&self) -> std::io::Result<()> {
        let bind_address = format!("{}:{}", self.ip, self.port);
        let listener = TcpListener::bind(&bind_address)?;

        let base_workers = thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(4);
        let worker_count = (base_workers * 2).max(4);
        let pool = ThreadPool::new(worker_count);

        println!(
            "{} listening on http://{} with {} workers",
            self.name, bind_address, worker_count
        );

        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                continue;
            };

            let server = self.clone();
            pool.execute(move || {
                server.handle_connection(stream);
            });
        }

        Ok(())
    }

    /// Read one client stream, parse request, resolve route, and write response.
    fn handle_connection(&self, mut stream: TcpStream) {
        let mut buffer = [0_u8; 16 * 1024];
        let bytes_read = match stream.read(&mut buffer) {
            Ok(bytes) if bytes > 0 => bytes,
            _ => return,
        };

        let raw = String::from_utf8_lossy(&buffer[..bytes_read]).to_string();
        let Some(request) = Request::parse(&raw) else {
            let _ = stream.write_all(Response::text(400, "bad request").to_http().as_bytes());
            let _ = stream.flush();
            return;
        };

        self.push_log(TrafficLog {
            timestamp_ms: now_ms(),
            direction: "incoming".to_string(),
            method: request.method.clone(),
            path: request.path.clone(),
            status_code: None,
        });

        let response = self.resolve(request.clone());

        self.push_log(TrafficLog {
            timestamp_ms: now_ms(),
            direction: "outgoing".to_string(),
            method: request.method,
            path: request.path,
            status_code: Some(response.status_code),
        });

        let _ = stream.write_all(response.to_http().as_bytes());
        let _ = stream.flush();
    }

    /// Find and execute a matching route.
    /// Returns 503 if paused, 404 if not found.
    fn resolve(&self, request: Request) -> Response {
        let routes = self
            .routes
            .lock()
            .expect("route registry lock poisoned");

        for route in routes.iter() {
            if route.method == request.method && route.path == request.path {
                if !route.enabled.load(Ordering::SeqCst) {
                    return Response::json(
                        503,
                        "{\"error\":\"api paused\",\"message\":\"enable endpoint from admin dashboard\"}",
                    );
                }

                return (route.handler)(request);
            }
        }

        Response::json(
            404,
            "{\"error\":\"route not found\",\"hint\":\"check method/path\"}",
        )
    }

    /// Save one traffic event and cap in-memory log size.
    fn push_log(&self, entry: TrafficLog) {
        let mut logs = self.logs.lock().expect("traffic log lock poisoned");
        logs.push(entry);

        if logs.len() > 500 {
            let extra = logs.len() - 500;
            logs.drain(0..extra);
        }
    }
}

/// Pulse is the high-level API surface for app authors.
///
/// Design idea:
/// - expressive and chainable like modern backend frameworks
/// - still explicit and Rust-native in ownership and typing
/// - supports plug-and-go modules via plug(...)
pub struct Pulse {
    server: Server,
}

impl Pulse {
    /// Start a new app instance.
    pub fn ignite(ip: &str, port: &str, name: &str) -> Self {
        Self {
            server: Server::new(ip, port, name),
        }
    }

    /// Register a route with any HTTP method.
    pub fn route<F>(self, method: &str, path: &str, handler: F) -> Self
    where
        F: Fn(Request) -> Response + Send + Sync + 'static,
    {
        self.server.register_route(method, path, handler);
        self
    }

    /// Register a GET endpoint.
    pub fn get<F>(self, path: &str, handler: F) -> Self
    where
        F: Fn(Request) -> Response + Send + Sync + 'static,
    {
        self.route("GET", path, handler)
    }

    /// Register a POST endpoint.
    pub fn post<F>(self, path: &str, handler: F) -> Self
    where
        F: Fn(Request) -> Response + Send + Sync + 'static,
    {
        self.route("POST", path, handler)
    }

    /// Register a PUT endpoint.
    pub fn put<F>(self, path: &str, handler: F) -> Self
    where
        F: Fn(Request) -> Response + Send + Sync + 'static,
    {
        self.route("PUT", path, handler)
    }

    /// Register a DELETE endpoint.
    pub fn delete<F>(self, path: &str, handler: F) -> Self
    where
        F: Fn(Request) -> Response + Send + Sync + 'static,
    {
        self.route("DELETE", path, handler)
    }

    /// Mount a detachable module/plugin.
    pub fn plug<P: ServerPlugin>(self, plugin: P) -> Self {
        self.server.attach_plugin(plugin);
        self
    }

    /// Run the app server.
    pub fn launch(self) -> std::io::Result<()> {
        self.server.run()
    }
}

type Job = Box<dyn FnOnce() + Send + 'static>;

/// WorkMessage is the internal command sent to worker threads.
enum WorkMessage {
    Run(Job),
    Shutdown,
}

/// Worker is one background thread waiting for jobs from the pool queue.
struct Worker {
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    /// Start one worker thread bound to the shared receiver queue.
    fn spawn(receiver: Arc<Mutex<mpsc::Receiver<WorkMessage>>>) -> Self {
        let handle = thread::spawn(move || loop {
            let message = {
                let guard = receiver.lock().expect("worker receiver lock poisoned");
                guard.recv()
            };

            match message {
                Ok(WorkMessage::Run(job)) => job(),
                Ok(WorkMessage::Shutdown) | Err(_) => break,
            }
        });

        Self {
            handle: Some(handle),
        }
    }
}

/// ThreadPool is a fixed set of worker threads reused for all requests.
///
/// Why this improves speed:
/// - avoids spawning a fresh thread per connection
/// - reduces allocator/scheduler overhead
/// - stabilizes performance under burst traffic
struct ThreadPool {
    sender: mpsc::Sender<WorkMessage>,
    workers: Vec<Worker>,
}

impl ThreadPool {
    /// Create a new pool with a fixed worker count.
    fn new(size: usize) -> Self {
        assert!(size > 0, "thread pool size must be > 0");

        let (sender, receiver) = mpsc::channel::<WorkMessage>();
        let shared_receiver = Arc::new(Mutex::new(receiver));

        let mut workers = Vec::with_capacity(size);
        for _ in 0..size {
            workers.push(Worker::spawn(shared_receiver.clone()));
        }

        Self { sender, workers }
    }

    /// Queue one job for execution by any available worker.
    fn execute<F>(&self, task: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let _ = self.sender.send(WorkMessage::Run(Box::new(task)));
    }
}

impl Drop for ThreadPool {
    /// Gracefully shut down all workers when pool is dropped.
    fn drop(&mut self) {
        for _ in 0..self.workers.len() {
            let _ = self.sender.send(WorkMessage::Shutdown);
        }

        for worker in &mut self.workers {
            if let Some(handle) = worker.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

fn split_path_and_query(full_path: &str) -> (String, HashMap<String, String>) {
    match full_path.find('?') {
        Some(pos) => (
            full_path[..pos].to_string(),
            parse_query(&full_path[pos + 1..]),
        ),
        None => (full_path.to_string(), HashMap::new()),
    }
}

fn parse_query(query_string: &str) -> HashMap<String, String> {
    let mut query = HashMap::new();

    for pair in query_string.split('&') {
        if pair.trim().is_empty() {
            continue;
        }

        let mut split = pair.splitn(2, '=');
        let key = split.next().unwrap_or("").trim();
        let value = split.next().unwrap_or("").trim();

        if !key.is_empty() {
            query.insert(key.to_string(), value.to_string());
        }
    }

    query
}

fn status_text(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}