mod utils;
use utils::admin::AdminModule;
use utils::http::{Pulse, Request, Response};

fn main() -> std::io::Result<()> {
    // Veloci Pulse style:
    // - ignite = create the app
    // - get/post/put/delete = add routes
    // - plug = mount detachable modules
    // - launch = start the server
    Pulse::ignite("0.0.0.0", "2026", "Veloci")
        .get("/", |_| {
            Response::new(302, "text/plain; charset=utf-8", "redirecting to /admin")
                .with_header("location", "/admin")
        })
        .get("/health", |_| {
            Response::json(200, "{\"status\":\"ok\",\"service\":\"veloci\"}")
                .with_header("x-powered-by", "veloci")
        })
        .post("/echo", |request: Request| {
            let user_agent = request.header("user-agent").unwrap_or("unknown");
            Response::text(
                200,
                format!(
                    "method={} path={} ua={} body={}",
                    request.method, request.path, user_agent, request.body
                ),
            )
        })
        .put("/echo", |request: Request| {
            Response::text(200, format!("updated payload={}", request.body))
        })
        .delete("/echo", |_| Response::json(200, "{\"deleted\":true}"))
        // Detachable module: mount admin controls and dashboard.
        .plug(AdminModule::new("/admin"))
        .launch()
}




