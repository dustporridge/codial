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

fn role_of(u: &Value) -> &str {
    u["role"]["layer"]
        .as_str()
        .or_else(|| u["role"]["category"].as_str())
        .unwrap_or("")
}

fn unit<'a>(v: &'a Value, needle: &str) -> &'a Value {
    v["units"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| {
            u["symbol"].as_str().unwrap_or("") == needle
                || u["file"].as_str().unwrap_or("").ends_with(needle)
        })
        .unwrap_or_else(|| panic!("unit `{needle}` not found in {}", v["units"]))
}

#[test]
fn p0_nestjs_object_controller_options() {
    let v = analyze(&[
        ("package.json", r#"{"dependencies":{"@nestjs/common":"^10.0.0"}}"#),
        (
            "src/auth.controller.ts",
            r#"import { Controller, Post } from '@nestjs/common';
@Controller({ path: 'auth/apple', version: '1' })
export class AuthAppleController {
  @Post('login')
  login() { return {}; }
}
"#,
        ),
    ]);
    let u = unit(&v, "src/auth.controller.ts");
    assert_eq!(role_of(u), "entry");
    assert!(u["routes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["method"] == "POST" && r["path"] == "/auth/apple/login"));
}

#[test]
fn p0_php_laravel_multi_controller_route_binding() {
    let v = analyze(&[
        ("composer.json", r#"{"require":{"laravel/framework":"^11.0"}}"#),
        (
            "routes/web.php",
            r#"<?php
use App\Http\Controllers\UsersController;
use App\Http\Controllers\ContactsController;
use Illuminate\Support\Facades\Route;
Route::get('users', [UsersController::class, 'index']);
Route::get('contacts', [ContactsController::class, 'index']);
"#,
        ),
        (
            "app/Http/Controllers/UsersController.php",
            r#"<?php
namespace App\Http\Controllers;
use App\Models\User;
class UsersController {
    public function index() { return User::all(); }
}
"#,
        ),
        (
            "app/Http/Controllers/ContactsController.php",
            r#"<?php
namespace App\Http\Controllers;
use App\Models\Contact;
class ContactsController {
    public function index() { return Contact::all(); }
}
"#,
        ),
    ]);
    assert_eq!(role_of(unit(&v, "UsersController")), "entry");
    assert_eq!(role_of(unit(&v, "ContactsController")), "entry");
    assert_eq!(v["chains"].as_array().unwrap().len(), 2);
}

#[test]
fn p0_ts_class_arrow_property_is_method_not_data() {
    let v = analyze(&[
        ("package.json", r#"{"dependencies":{"express":"^4.18.0"}}"#),
        (
            "src/userController.ts",
            r#"export class UserController {
  public getUsers = async (req: any, res: any) => {
    return res.json([]);
  };
}
"#,
        ),
    ]);
    let u = unit(&v, "src/userController.ts");
    assert_ne!(role_of(u), "data");
    assert!(u["methods"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["name"] == "getUsers"));
}

#[test]
fn p0_hono_zod_openapi_cross_file_routes() {
    let v = analyze(&[
        (
            "package.json",
            r#"{"dependencies":{"hono":"^4.0.0","@hono/zod-openapi":"^0.18.0"}}"#,
        ),
        (
            "src/tasks.routes.ts",
            r#"import { createRoute } from "@hono/zod-openapi";
export const list = createRoute({ path: "/tasks", method: "get" });
"#,
        ),
        (
            "src/tasks.handlers.ts",
            r#"export const list = async (c: any) => c.json([]);"#,
        ),
        (
            "src/tasks.index.ts",
            r#"import { createRouter } from "./app";
import * as routes from "./tasks.routes";
import * as handlers from "./tasks.handlers";
const router = createRouter().openapi(routes.list, handlers.list);
export default router;
"#,
        ),
    ]);
    let u = unit(&v, "src/tasks.index.ts");
    assert_eq!(role_of(u), "entry");
    assert!(u["routes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["method"] == "GET" && r["path"] == "/tasks"));
}

#[test]
fn p0_go_database_sql_chained_field_receiver() {
    let v = analyze(&[
        ("go.mod", "module demo\ngo 1.22\n"),
        (
            "repo/article.go",
            r#"package repo
import (
    "context"
    "database/sql"
)
type ArticleRepository struct {
    Conn *sql.DB
}
func (m *ArticleRepository) Store(ctx context.Context) error {
    query := "INSERT INTO article(title) VALUES(?)"
    _, err := m.Conn.ExecContext(ctx, query)
    return err
}
"#,
        ),
    ]);
    let u = unit(&v, "ArticleRepository");
    assert_eq!(role_of(u), "foundation");
    assert!(!u["tables"].as_array().unwrap().is_empty());
}

#[test]
fn p1_java_spring_data_repository_and_mapped_superclass() {
    let v = analyze(&[
        (
            "pom.xml",
            "<project><dependencies><dependency><artifactId>spring-boot-starter-data-jpa</artifactId></dependency></dependencies></project>",
        ),
        (
            "src/main/java/demo/BaseEntity.java",
            r#"package demo;
import jakarta.persistence.MappedSuperclass;
@MappedSuperclass
public class BaseEntity {
    private Integer id;
    public Integer getId() { return id; }
}
"#,
        ),
        (
            "src/main/java/demo/VetRepository.java",
            r#"package demo;
import org.springframework.data.repository.Repository;
public interface VetRepository extends Repository<BaseEntity, Integer> {}
"#,
        ),
    ]);
    assert_eq!(role_of(unit(&v, "BaseEntity")), "data");
    assert_eq!(role_of(unit(&v, "VetRepository")), "foundation");
}

#[test]
fn p1_python_sqlmodel_crud_and_models() {
    let v = analyze(&[
        ("pyproject.toml", "[project]\ndependencies = [\"fastapi\", \"sqlmodel\"]\n"),
        (
            "app/models.py",
            r#"from sqlmodel import SQLModel, Field
class User(SQLModel, table=True):
    id: int | None = Field(default=None, primary_key=True)
    email: str
"#,
        ),
        (
            "app/crud.py",
            r#"from sqlmodel import Session, select
from app.models import User
def get_user(session: Session, email: str):
    stmt = select(User).where(User.email == email)
    return session.exec(stmt).first()
"#,
        ),
    ]);
    assert_eq!(role_of(unit(&v, "User")), "data");
    assert_eq!(role_of(unit(&v, "crud")), "foundation");
}

#[test]
fn p1_csharp_mediatr_handler_stays_core_with_ef_exit() {
    let v = analyze(&[
        (
            "Demo.csproj",
            "<Project><ItemGroup><PackageReference Include=\"Microsoft.EntityFrameworkCore\" /></ItemGroup></Project>",
        ),
        (
            "CreateTodoCommandHandler.cs",
            r#"using Microsoft.EntityFrameworkCore;
namespace Demo;
public class CreateTodoCommandHandler : IRequestHandler<CreateTodoCommand, int>
{
    private readonly AppDbContext _context;
    public async Task<int> Handle(CreateTodoCommand req)
    {
        await _context.SaveChangesAsync();
        return 1;
    }
}
"#,
        ),
    ]);
    let u = unit(&v, "CreateTodoCommandHandler");
    assert_eq!(role_of(u), "function");
}

#[test]
fn p1_vue3_wrapped_request_api_and_layout_shell() {
    let v = analyze(&[
        ("package.json", r#"{"dependencies":{"vue":"^3.4.0","vue-router":"^4.0.0","axios":"^1.6.0","pinia":"^2.1.0"}}"#),
        (
            "src/http/axios.ts",
            r#"import axios from "axios";
function createInstance() { return axios.create(); }
function createRequest(inst: any) { return (cfg: any) => inst(cfg); }
const instance = createInstance();
export const request = createRequest(instance);
"#,
        ),
        (
            "src/apis/users.ts",
            r#"import { request } from "../http/axios";
export function getUsers() {
  return request({ url: "users/me", method: "get" });
}
"#,
        ),
        (
            "src/layouts/AppMain.vue",
            r#"<script setup lang="ts"></script><template><RouterView /></template>"#,
        ),
        (
            "src/layouts/LeftMode.vue",
            r#"<script setup lang="ts">
import AppMain from "./AppMain.vue";
</script>
<template><div><AppMain /></div></template>"#,
        ),
    ]);
    assert_eq!(role_of(unit(&v, "src/apis/users.ts")), "foundation");
    assert_eq!(role_of(unit(&v, "src/layouts/LeftMode.vue")), "support");
}

#[test]
fn p1_kotlin_exposed_orm() {
    let v = analyze(&[
        ("build.gradle.kts", "dependencies { implementation(\"org.jetbrains.exposed:exposed-core:1.0.0\") }"),
        (
            "src/main/kotlin/db/mapping.kt",
            r#"package demo.db
import org.jetbrains.exposed.v1.core.dao.id.IntIdTable
import org.jetbrains.exposed.v1.dao.IntEntity
object TaskTable : IntIdTable("task") {
    val name = varchar("name", 50)
}
class TaskDAO(id: Int) : IntEntity(id) {}
"#,
        ),
        (
            "src/main/kotlin/repo/TaskRepo.kt",
            r#"package demo.repo
import demo.db.TaskTable
import org.jetbrains.exposed.v1.jdbc.deleteWhere
class PostgresTaskRepository {
    fun remove(name: String) {
        TaskTable.deleteWhere { name }
    }
}
"#,
        ),
    ]);
    assert_eq!(role_of(unit(&v, "TaskTable")), "data");
    assert_eq!(role_of(unit(&v, "TaskDAO")), "data");
    assert_eq!(role_of(unit(&v, "PostgresTaskRepository")), "foundation");
}
