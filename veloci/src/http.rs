/*
the stuff thats implemented here :)
> http
each request has a 
method  ->  enum 
path    ->  string -> in runtime uses regex to match the path and extract params
query   ->  string -> parsed into a map of key-value pairs
headers ->  map of key-value pairs
params  ->  map of key-value pairs
body    ->  string

request functions:
parse -> parse a raw http request into a Request struct
param -> get a param from the params map

response has a status code, headers, and body
response functions:
new -> create a new response with a status code and body
text -> create a new response with a status code and text body
json -> create a new response with a status code and JSON body
status -> set the status code of the response
header -> add a header to the response
into_bytes -> convert the response to a vector of bytes

display for method enum

*/





use std::collections::HashMap;
use std::fmt;

// the method enum 
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Method {
    GET,
    POST,
    PUT,
    DELETE,
    PATCH,
    OPTIONS,
    HEAD,
}

// the method enum impl
impl Method {
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "GET" => Some(Self::GET),
            "POST" => Some(Self::POST),
            "PUT" => Some(Self::PUT),
            "DELETE" => Some(Self::DELETE),
            "PATCH" => Some(Self::PATCH),
            "OPTIONS" => Some(Self::OPTIONS),
            "HEAD" => Some(Self::HEAD),
            _ => None,
        }
    }
}


///  the request struct 
pub struct Request<'a> {
    pub method: Method,
    pub path: &'a str,
    pub query: HashMap<&'a str, &'a str>,
    pub headers: HashMap<&'a str, &'a str>,
    pub params: HashMap<String, String>,
    pub body: &'a str,
}

// the method request impl
impl<'a> Request<'a> {
    pub fn parse(raw: &'a str) -> Result<Self, &'static str> {
        let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
        let mut lines = head.lines();

        let request_line = lines.next().ok_or("Empty request")?;
        let mut parts = request_line.split_whitespace();

        let method_str = parts.next().ok_or("Missing HTTP method")?;
        let full_target = parts.next().ok_or("Missing target URI")?;

        let method = Method::from_str(method_str).ok_or("Unsupported HTTP method")?;

        let (path, query_str) = match full_target.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (full_target, None),
        };

        let mut query = HashMap::new();
        if let Some(q) = query_str {
            for pair in q.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    query.insert(k, v);
                }
            }
        }

        let mut headers = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim(), v.trim());
            }
        }

        Ok(Self {
            method,
            path,
            query,
            headers,
            params: HashMap::new(),
            body,
        })
    }

    pub fn param(&self, key: &str) -> Option<&str> {
        self.params.get(key).map(|s| s.as_str())
    }
}

///  the response struct 
pub struct Response {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "text/plain; charset=utf-8".to_string());
        headers.insert("Connection".to_string(), "close".to_string());

        Self {
            status,
            headers,
            body: body.into(),
        }
    }

    pub fn text(body: impl Into<String>) -> Self {
        Self::new(200, body.into().into_bytes())
    }

    pub fn json(body: impl Into<String>) -> Self {
        Self::new(200, body.into().into_bytes())
            .header("Content-Type", "application/json")
    }

    pub fn status(mut self, code: u16) -> Self {
        self.status = code;
        self
    }

    pub fn header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.insert(key.into(), value.into());
        self
    }

    pub(crate) fn into_bytes(mut self) -> Vec<u8> {
        self.headers
            .insert("Content-Length".to_string(), self.body.len().to_string());

        let status_text = match self.status {
            200 => "OK",
            201 => "Created",
            204 => "No Content",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            500 => "Internal Server Error",
            _ => "OK",
        };

        let mut head = format!("HTTP/1.1 {} {}\r\n", self.status, status_text);
        for (k, v) in &self.headers {
            head.push_str(&format!("{}: {}\r\n", k, v));
        }
        head.push_str("\r\n");

        let mut raw = head.into_bytes();
        raw.extend_from_slice(&self.body);
        raw
    }
}

//  the method display impl
impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self)
    }
}