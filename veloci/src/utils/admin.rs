use super::http::{Request, Response, RouteInfo, Server, ServerPlugin, TrafficLog};

const ADMIN_DASHBOARD_HTML: &str = include_str!("../../static/index.html");

#[derive(Clone)]
pub struct AdminModule {
    base_path: String,
}

impl AdminModule {
    pub fn new(base_path: &str) -> Self {
        Self {
            base_path: base_path.trim_end_matches('/').to_string(),
        }
    }
}

impl ServerPlugin for AdminModule {
    fn register(&self, server: &Server) {
        let ui_path = self.base_path.clone();
        let ui_path_for_handler = ui_path.clone();
        let routes_path = format!("{}/api/routes", self.base_path);
        let toggle_path = format!("{}/api/routes/toggle", self.base_path);
        let traffic_path = format!("{}/api/traffic", self.base_path);

        server.register_route("GET", &ui_path, move |_| {
            Response::html(200, dashboard_html(&ui_path_for_handler))
        });

        let server_for_routes = server.clone();
        server.register_route("GET", &routes_path, move |_| {
            let routes = server_for_routes.list_routes();
            Response::json(200, routes_to_json(&routes))
        });

        let server_for_toggle = server.clone();
        let admin_path_for_toggle = self.base_path.clone();
        server.register_route("POST", &toggle_path, move |request: Request| {
            let method = request.query_param("method").unwrap_or("").to_uppercase();
            let path = request.query_param("path").unwrap_or("").to_string();
            let enabled = request
                .query_param("enabled")
                .map(|value| value == "true")
                .unwrap_or(true);

            if method.is_empty() || path.is_empty() {
                return Response::json(
                    400,
                    "{\"error\":\"method and path query params are required\"}",
                );
            }

            if path.starts_with(&admin_path_for_toggle) {
                return Response::json(
                    400,
                    "{\"error\":\"admin endpoints cannot be paused from dashboard\"}",
                );
            }

            let updated = server_for_toggle.set_route_enabled(&method, &path, enabled);
            if !updated {
                return Response::json(404, "{\"error\":\"route not found\"}");
            }

            Response::json(
                200,
                format!(
                    "{{\"ok\":true,\"method\":\"{}\",\"path\":\"{}\",\"enabled\":{}}}",
                    method,
                    json_escape(&path),
                    enabled
                ),
            )
        });

        let server_for_traffic = server.clone();
        server.register_route("GET", &traffic_path, move |_| {
            let logs = server_for_traffic.recent_logs(200);
            Response::json(200, logs_to_json(&logs))
        });
    }
}

fn routes_to_json(routes: &[RouteInfo]) -> String {
    let mut json = String::from("[");
    for (index, route) in routes.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }

        json.push_str(&format!(
            "{{\"method\":\"{}\",\"path\":\"{}\",\"enabled\":{}}}",
            json_escape(&route.method),
            json_escape(&route.path),
            route.enabled
        ));
    }
    json.push(']');
    json
}

fn logs_to_json(logs: &[TrafficLog]) -> String {
    let mut json = String::from("[");
    for (index, log) in logs.iter().enumerate() {
        if index > 0 {
            json.push(',');
        }

        let status = match log.status_code {
            Some(code) => code.to_string(),
            None => "null".to_string(),
        };

        json.push_str(&format!(
            "{{\"timestampMs\":{},\"direction\":\"{}\",\"method\":\"{}\",\"path\":\"{}\",\"statusCode\":{}}}",
            log.timestamp_ms,
            json_escape(&log.direction),
            json_escape(&log.method),
            json_escape(&log.path),
            status
        ));
    }
    json.push(']');
    json
}

fn json_escape(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

fn dashboard_html(base_path: &str) -> String {
    ADMIN_DASHBOARD_HTML.replace("__ADMIN_BASE__", base_path)
}