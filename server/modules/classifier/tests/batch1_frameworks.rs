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
    json!({"units": a.units, "entries": a.entries, "chains": a.chains})
}

fn has_route(v: &Value, verb: &str, path: &str) -> bool {
    v["units"].as_array().unwrap().iter().any(|u| {
        u["routes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["method"] == verb && r["path"] == path)
    })
}

#[test]
fn go_chi_and_legacy_gorm() {
    let v = analyze(&[
        (
            "go.mod",
            "module example\ngo 1.22\nrequire (\n\tgithub.com/go-chi/chi/v5 v5.0.12\n\tgithub.com/jinzhu/gorm v1.9.16\n)\n",
        ),
        (
            "router.go",
            r#"package api
import (
    "net/http"
    "github.com/go-chi/chi/v5"
    "github.com/jinzhu/gorm"
)
type Skipper func(r *http.Request) bool
type Article struct { ID int }
func OpenDB() *gorm.DB { return gorm.Open("sqlite3", "test.db") }
func Routes(db *gorm.DB) {
    r := chi.NewRouter()
    r.Route("/api", func(r chi.Router) {
        r.Route("/articles", func(r chi.Router) {
            r.Get("/", listArticles)
            r.Post("/", createArticle)
        })
    })
}
func listArticles(w http.ResponseWriter, r *http.Request) {
    var db *gorm.DB
    var items []Article
    db.Find(&items)
}
func createArticle(w http.ResponseWriter, r *http.Request) {}
"#,
        ),
    ]);
    assert!(has_route(&v, "GET", "/api/articles/"));
    assert!(has_route(&v, "POST", "/api/articles/"));
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "Skipper" && u["role"]["category"] == "support"));
    assert!(units
        .iter()
        .any(|u| !u["tables"].as_array().unwrap().is_empty()));
}

#[test]
fn rust_actix_scope_seaorm_diesel_tonic() {
    let v = analyze(&[
        (
            "Cargo.toml",
            "[dependencies]\nactix-web=\"4\"\nsea-orm=\"1\"\ndiesel=\"2\"\ntonic=\"0.12\"\n",
        ),
        (
            "src/lib.rs",
            r#"use actix_web::web;
use sea_orm::EntityTrait;
use diesel::prelude::*;

#[derive(DeriveEntityModel)]
#[sea_orm(table_name = "articles")]
pub struct Model { pub id: i32 }

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/api")
            .service(
                web::resource("/users")
                    .route(web::post().to(register))
                    .route(web::get().to(list_users)),
            ),
    );
}
pub async fn register() {
    articles::Entity::insert(model);
}
pub async fn list_users() {
    diesel::insert_into(users::table);
}
pub struct GreeterImpl;
#[tonic::async_trait]
impl Greeter for GreeterImpl {
    async fn say_hello(&self) {}
}
"#,
        ),
    ]);
    assert!(has_route(&v, "POST", "/api/users"));
    assert!(has_route(&v, "GET", "/api/users"));
    assert!(has_route(&v, "GRPC", "/Greeter/say_hello"));
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "Model" && u["role"]["category"] == "data"));
    let tables: Vec<&str> = units
        .iter()
        .flat_map(|u| u["tables"].as_array().unwrap().iter())
        .filter_map(|t| t["via"].as_str())
        .collect();
    assert!(tables.contains(&"sea-orm"));
    assert!(tables.contains(&"diesel"));
}

#[test]
fn ts_hono_koa_trpc_electron_rn() {
    let v = analyze(&[
        (
            "package.json",
            r#"{"dependencies":{"hono":"4","@koa/router":"12","@trpc/server":"11","electron":"30","react-native":"0.74"}}"#,
        ),
        (
            "src/hono.ts",
            r#"import { Hono } from 'hono';
const app = new Hono().basePath('/api');
app.get('/health', (c) => c.text('ok'));
"#,
        ),
        (
            "src/koa.ts",
            r#"import Router from '@koa/router';
const router = new Router({ prefix: '/v1' });
router.post('/orders', (ctx) => { ctx.body = 'ok'; });
"#,
        ),
        (
            "src/trpc.ts",
            r#"import { router, publicProcedure } from '@trpc/server';
export const appRouter = router({
  getUser: publicProcedure.query(() => ({ id: 1 })),
  createUser: publicProcedure.mutation(() => ({ ok: true })),
});
"#,
        ),
        (
            "src/main.ts",
            r#"import { ipcMain } from 'electron';
ipcMain.handle('file:open', async () => 'data');
"#,
        ),
        (
            "src/App.tsx",
            r#"import React from 'react';
export function App() {
  return <Stack.Navigator><Stack.Screen name="Home" component={HomeScreen} /></Stack.Navigator>;
}
"#,
        ),
        ("e2e/smoke.ts", "export function shouldSkip() {}"),
        ("jest.config.ts", "export default {};"),
    ]);
    assert!(has_route(&v, "GET", "/api/health"));
    assert!(has_route(&v, "POST", "/v1/orders"));
    assert!(has_route(&v, "GET", "/trpc/getUser"));
    assert!(has_route(&v, "POST", "/trpc/createUser"));
    assert!(has_route(&v, "IPC", "/ipc/file:open"));
    assert!(has_route(&v, "SCREEN", "/Home"));
    let files: Vec<&str> = v["units"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|u| u["file"].as_str())
        .collect();
    assert!(!files.iter().any(|f| f.contains("e2e/") || f.contains("jest.config")));
}

#[test]
fn python_django_flask_celery() {
    let v = analyze(&[
        (
            "requirements.txt",
            "django==5.0\ndjangorestframework==3.15\nflask==3.0\ncelery==5.4\n",
        ),
        (
            "app/models.py",
            r#"from django.db import models
class Article(models.Model):
    title = models.CharField(max_length=100)
"#,
        ),
        (
            "app/views.py",
            r#"from rest_framework.views import APIView
from app.models import Article
class ArticleView(APIView):
    def get(self, request):
        return Article.objects.all()
"#,
        ),
        (
            "app/urls.py",
            r#"from django.urls import path
from app.views import ArticleView
urlpatterns = [
    path('api/articles/', ArticleView.as_view()),
]
"#,
        ),
        (
            "app/flask_api.py",
            r#"from flask import Blueprint
bp = Blueprint('health', __name__, url_prefix='/flask')
@bp.route('/ping', methods=['GET', 'POST'])
def ping():
    return 'pong'
"#,
        ),
        (
            "app/tasks.py",
            r#"from celery import shared_task
@shared_task
def send_digest(user_id):
    return user_id
"#,
        ),
    ]);
    assert!(has_route(&v, "GET", "/api/articles/"));
    assert!(has_route(&v, "GET", "/flask/ping"));
    assert!(has_route(&v, "POST", "/flask/ping"));
    assert!(has_route(&v, "TASK", "/task/send_digest"));
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "Article" && u["role"]["category"] == "data"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "ArticleView" && !u["tables"].as_array().unwrap().is_empty()));
}
