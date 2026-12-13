use veloci::{Response, Veloci};

fn main() -> std::io::Result<()> {
    let mut app = Veloci::new().workers(8);

    app.get("/", |_| Response::text("Veloci is running"));

    app.get("/users/:id", |req| {
        let id = req.param("id").unwrap_or("0");
        let role = req.query.get("role").copied().unwrap_or("guest");
        Response::json(format!(r#"{{"id":"{}","role":"{}"}}"#, id, role))
    });

    app.post("/echo", |req| {
        Response::text(req.body).status(201)
    });
    println!("Listening on http://127.0.0.1:18080");
    app.listen("127.0.0.1:18080")
}