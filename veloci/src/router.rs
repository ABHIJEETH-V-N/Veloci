use crate::http::{Method, Request, Response};
use std::collections::HashMap;
use std::sync::Arc;

pub type Handler = Arc<dyn Fn(&Request) -> Response + Send + Sync + 'static>;

enum Segment {
    Static(String),
    Param(String),
}

struct Route {
    method: Method,
    segments: Vec<Segment>,
    handler: Handler,
}

#[derive(Default)]
pub struct Router {
    routes: Vec<Route>,
}

impl Router {
    pub fn new() -> Self {
        Self { routes: Vec::new() }
    }

    pub fn add<F>(&mut self, method: Method, pattern: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        let segments = Self::compile(pattern);
        self.routes.push(Route {
            method,
            segments,
            handler: Arc::new(handler),
        });
    }

    pub fn get<F>(&mut self, pattern: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.add(Method::GET, pattern, handler);
    }

    pub fn post<F>(&mut self, pattern: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.add(Method::POST, pattern, handler);
    }

    pub fn put<F>(&mut self, pattern: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.add(Method::PUT, pattern, handler);
    }

    pub fn delete<F>(&mut self, pattern: &str, handler: F)
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        self.add(Method::DELETE, pattern, handler);
    }

    fn compile(pattern: &str) -> Vec<Segment> {
        pattern
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .map(|seg| {
                if let Some(param) = seg.strip_prefix(':') {
                    Segment::Param(param.to_string())
                } else {
                    Segment::Static(seg.to_string())
                }
            })
            .collect()
    }

    pub(crate) fn dispatch(&self, req: &mut Request) -> Response {
        let req_segments: Vec<&str> = req
            .path
            .trim_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();

        for route in &self.routes {
            if route.method != req.method || route.segments.len() != req_segments.len() {
                continue;
            }

            let mut params = HashMap::new();
            let mut matched = true;

            for (pat, actual) in route.segments.iter().zip(req_segments.iter()) {
                match pat {
                    Segment::Static(s) if s == actual => {}
                    Segment::Param(name) => {
                        params.insert(name.clone(), (*actual).to_string());
                    }
                    _ => {
                        matched = false;
                        break;
                    }
                }
            }

            if matched {
                req.params = params;
                return (route.handler)(req);
            }
        }

        Response::new(404, "Not Found")
    }
}