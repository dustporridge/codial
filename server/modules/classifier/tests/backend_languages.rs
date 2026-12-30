use codial_classifier::scan;
use serde_json::{json, Value};
fn analyze(files: &[(&str, &str)]) -> Value {
    let dir = tempfile::tempdir().unwrap();
    for (path, s) in files {
        let file = dir.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, s).unwrap();
    }
    let a = scan::project("p", dir.path(), &[]).unwrap();
    assert!(a.parse_issues.is_empty(), "{:?}", a.parse_issues);
    json!({"units":a.units,"entries":a.entries,"chains":a.chains,"edges":a.method_edges})
}

#[test]
fn rust_backends() {
    let v = analyze(&[
        (
            "Cargo.toml",
            "[dependencies]\naxum=\"0.8\"\nactix-web=\"4\"\nsqlx=\"0.8\"",
        ),
        (
            "src/lib.rs",
            r#"use axum::{Router,routing::get};
 mod handlers;
 pub trait Store { fn read(&self); }
 struct Repository { pool: Pool }
 impl Store for Repository { fn read(&self) { sqlx::query("SELECT * FROM users"); } }
 fn router(){Router::new().route("/orders", get(handlers::list).post(create));}
 async fn create(){sqlx::query!("INSERT INTO orders (id) VALUES ($1)", id);}
 #[actix_web::delete("/items/{id}")]
 async fn remove(){sqlx::query("DELETE FROM items WHERE id = ?");}
 "#,
        ),
        (
            "src/handlers.rs",
            r#"pub async fn list(){load().await}
 async fn load(){sqlx::query_as!(Order,"SELECT * FROM sales");}"#,
        ),
    ]);
    let units = v["units"].as_array().unwrap();
    assert!(units.iter().any(|u| u["symbol"] == "Repository"
        && u["role"]["layer"] == "foundation"
        && u["methods"][0]["name"] == "read"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "Store" && u["signals"]["contract"] == true));
    for (verb, path, target) in [
        ("GET", "/orders", "sales"),
        ("POST", "/orders", "orders"),
        ("DELETE", "/items/{id}", "items"),
    ] {
        let chain = route(&v, verb, path);
        assert_eq!(exits(&v, &chain), [target], "{chain}");
    }
    assert_eq!(v["entries"].as_array().unwrap().len(), 3);
}

#[test]
fn go_backends() {
    let v = analyze(&[
        ("go.mod", "module example\ngo 1.23\n"),
        (
            "router.go",
            r#"package api
import (
 "net/http"
 "github.com/gin-gonic/gin"
 "github.com/labstack/echo/v4"
 "github.com/gofiber/fiber/v2"
 "google.golang.org/grpc"
)
func routes() {
 http.HandleFunc("POST /orders", list)
 r := gin.Default()
 api := r.Group("/api")
 api.GET("/users", users)
 e := echo.New()
 e.DELETE("/echo", list)
 f := fiber.New()
 f.Put("/fiber", users)
 pb.RegisterOrdersServer(grpc.NewServer(), &Server{})
}
"#,
        ),
        (
            "api.go",
            r#"package api
import "github.com/jmoiron/sqlx"
import "gorm.io/gorm"
type Server struct {}
type User struct { Id int; Name string }
type Repository interface { Read() error }
func (s *Server) Find(ctx context.Context, request *Request) (*Reply,error) {return nil,nil}
func list(){ readOrders() }
func readOrders(){db.Select(&items,"select * from orders")}
func users(){db.Table("users").Find(&items)}
"#,
        ),
    ]);
    for (verb, path, target) in [
        ("GET", "/api/users", "users"),
        ("POST", "/orders", "orders"),
        ("DELETE", "/echo", "orders"),
        ("PUT", "/fiber", "users"),
    ] {
        let chain = route(&v, verb, path);
        assert_eq!(exits(&v, &chain), [target], "{chain}");
    }
    assert!(v["units"]
        .as_array()
        .unwrap()
        .iter()
        .any(|u| u["symbol"] == "User"
            && u["role"]["category"] == "data"
            && u["fields"].as_array().unwrap().len() == 2));
    route(&v, "GRPC", "/Orders/Find");
    assert_eq!(v["entries"].as_array().unwrap().len(), 5);
}
fn route(v: &Value, verb: &str, path: &str) -> Value {
    v["chains"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["trigger"]["method"] == verb && e["trigger"]["path"] == path)
        .unwrap_or_else(|| panic!("missing {verb} {path}: {}", v["entries"]))
        .clone()
}
fn exits(v: &Value, chain: &Value) -> Vec<String> {
    v["units"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|u| u["exitPoints"].as_array().into_iter().flatten())
        .filter(|e| chain["exitPointIds"].as_array().unwrap().contains(&e["id"]))
        .filter_map(|e| e["target"].as_str().map(str::to_owned))
        .collect()
}
#[test]
fn node_backends() {
    let v = analyze(&[
        (
            "package.json",
            r#"{"dependencies":{"express":"*","next":"*","@nestjs/common":"*","@prisma/client":"*","drizzle-orm":"*","fastify":"*"}}"#,
        ),
        (
            "server.js",
            r#"const express = require('express'); const app=express();
 app.get('/orders',async (req,res)=>res.json(await prisma.order.findMany()));
 app.post('/items',async (req,res)=>db.insert(items).values(req.body));
 app.get(dynamic, cb); client.get('/external');"#,
        ),
        (
            "fast.ts",
            r#"import Fastify from 'fastify'; const app=Fastify();
 function list() {return db.select().from(users)}
 app.get('/users',list);"#,
        ),
        (
            "app/api/users/[id]/route.ts",
            r#"export async function GET(){return prisma.user.findUnique({});}"#,
        ),
        (
            "controller.ts",
            r#"import { Controller, Get } from '@nestjs/common';
 @Controller('todos') export class Todos {
 @Get(':id') getTodo(){return this.prisma.todo.findMany();}
 }"#,
        ),
    ]);
    for (verb, path, target) in [
        ("GET", "/orders", "order"),
        ("POST", "/items", "items"),
        ("GET", "/users", "users"),
        ("GET", "/api/users/{id}", "user"),
        ("GET", "/todos/:id", "todo"),
    ] {
        let chain = route(&v, verb, path);
        assert_eq!(chain["trigger"]["kind"], "http");
        assert_eq!(exits(&v, &chain), [target], "{path}: {chain}");
    }
    assert_eq!(v["entries"].as_array().unwrap().len(), 5);
}

#[test]
#[ignore = "scans the checkout for a local smoke test"]
fn codial_server() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let analysis = scan::project("server", &root, &["rust".to_string()]).unwrap();
    let http = analysis.entries.iter().filter(|e| e.kind == "http").count();
    eprintln!(
        "units {} entries {} HTTP {} edges {} diagnostics {}",
        analysis.units.len(),
        analysis.entries.len(),
        http,
        analysis.method_edges.len(),
        analysis.parse_issues.len()
    );
    for p in &analysis.parse_issues {
        eprintln!("{} {}", p.file, p.reason);
    }
    assert!(analysis.parse_issues.is_empty());
    assert!(http > 10);
    assert!(analysis
        .entries
        .iter()
        .any(|e| e.route.path == "/api/sync-state"));
}

#[test]
fn imported_handlers_and_method_scoped_queries() {
    let v=analyze(&[
        ("package.json",r#"{"dependencies":{"express":"*","@prisma/client":"*","@nestjs/common":"*","next":"*","fastify":"*"}}"#),
        ("routes.mjs","import express from 'express'; import { list } from './service.mjs'; const app=express(); app.get('/imports', list);"),
        ("service.mjs","export async function list(){return prisma.user.findMany()}"),
        ("controllers.ts","import {OrderService} from './order.service';\n@Controller('orders') export class Orders { constructor(private readonly service: OrderService){} @Get() getAll(){ return this.service.read() } }"),
        ("order.service.ts","@Injectable() export class OrderService { read(){ return prisma.order.findMany(); } }"),
        ("api.ts","import Fastify from 'fastify';const api=Fastify();api.get('/a',()=>prisma.a.findMany());api.get('/b',()=>prisma.b.findMany());"),
        ("pages/api/[id].ts","export default async function handle(){ return prisma.page.findFirst(); }"),
    ]);
    for (verb, path, model) in [
        ("GET", "/imports", "user"),
        ("GET", "/orders", "order"),
        ("GET", "/a", "a"),
        ("GET", "/b", "b"),
        ("ANY", "/api/{id}", "page"),
    ] {
        let c = route(&v, verb, path);
        assert_eq!(exits(&v, &c), [model], "{path}: {c} edges {}", v["edges"]);
    }
}
#[test]
fn go_receivers_and_inline_handlers() {
    let v = analyze(&[
        ("go.mod", "module x\nrequire gorm.io/gorm v1.0.0"),
        (
            "main.go",
            r#"package main
import "net/http"
type Controller struct {}
type Order struct { ID int }
func (c *Controller) List(){var rows []Order; db.Find(&rows)}
func main(){
 mux:=http.NewServeMux()
 c:=&Controller{}
 mux.HandleFunc("GET /list",c.List)
 mux.HandleFunc("/admin",func(w http.ResponseWriter,r *http.Request){db.Table("logs").Find(&logs)})
}"#,
        ),
    ]);
    assert_eq!(exits(&v, &route(&v, "GET", "/list")), ["Order"]);
    assert_eq!(exits(&v, &route(&v, "ANY", "/admin")), ["logs"]);
}
#[test]
fn mixed_language_cache_and_profile_isolation() -> anyhow::Result<()> {
    use codial_classifier::model::{ProfileSelection, ProjectIndex};
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let put = |name: &str, s: &str| std::fs::write(root.join(name), s);
    put(
        "main.go",
        "package api\nimport \"net/http\"\nfunc main(){http.HandleFunc(\"GET /a\",read)}",
    )?;
    put("read.go", "package api\nfunc read(){}")?;
    put(
        "lib.rs",
        "use axum::routing::get;\nfn app(){Router::new().route(\"/r\",get(read));} fn read(){}",
    )?;
    put("index.ts","import express from 'express'; const app=express(); function read(){} app.get('/ts',read);")?;
    let mut cache = ProjectIndex::default();
    let mut run = |profile: &ProfileSelection| {
        scan::indexed_project(
            "mixed",
            root,
            &[],
            profile,
            &[],
            Default::default(),
            &mut cache,
        )
    };
    let mut settings = ProfileSelection::default();
    let first = run(&settings)?;
    assert_eq!(first.entries.len(), 3);
    let warm = run(&settings)?;
    assert_eq!(warm.reused, first.units.len());
    assert_eq!(json!(warm.entries), json!(first.entries));
    put(
        "main.go",
        "package api\nimport \"net/http\"\nfunc main(){http.HandleFunc(\"GET /b\",read)}",
    )?;
    let edited = run(&settings)?;
    assert_eq!(edited.reused + 1, first.units.len());
    assert!(edited.entries.iter().all(|e| e.route.path != "/a"));
    assert!(edited.entries.iter().any(|e| e.route.path == "/b"));
    settings.enabled.insert("net-http".into(), false);
    let partial = run(&settings)?;
    assert_eq!(partial.entries.len(), 2);
    settings.generic_only = true;
    let generic = run(&settings)?;
    assert!(generic.entries.is_empty());
    assert!(generic
        .units
        .iter()
        .any(|u| u.stack == "rust" && !u.methods.is_empty()));
    Ok(())
}

#[test]
fn test_only_and_dynamic_registrations_do_not_create_production_routes() {
    let v=analyze(&[
        ("prod.go","package service\nfunc fetch() {}"),
        ("prod_test.go","package service\nimport \"net/http\"\nfunc TestMock(){http.HandleFunc(\"/mock\",fetch)}"),
        ("lib.rs","use axum::routing::get;\nfn fetch(){}\nfn app(){ Router::new().route(dynamic(),get(fetch)); }"),
        ("http.ts","import express from 'express';\nconst app=express(); app.get(prefix + '/user',getUser); client.get('/not-an-entry');"),
    ]);
    assert_eq!(v["entries"], json!([]));
}
