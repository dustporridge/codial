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
fn kotlin_android_spring_ktor() {
    let v = analyze(&[
        (
            "build.gradle.kts",
            "dependencies { implementation(\"androidx.room:room-runtime:2.6.0\")\nimplementation(\"com.squareup.retrofit2:retrofit:2.11.0\")\nimplementation(\"io.ktor:ktor-server-core:2.3.0\")\nimplementation(\"org.springframework.boot:spring-boot-starter-web:3.2.0\") }",
        ),
        (
            "src/ArticleDao.kt",
            r#"package com.demo.data
import androidx.room.Dao
import androidx.room.Entity
import androidx.room.Query

@Entity
data class ArticleEntity(val id: Int, val title: String)

@Dao
interface ArticleDao {
    @Query("SELECT * FROM articles")
    fun listAll(): List<ArticleEntity>
}
"#,
        ),
        (
            "src/ArticleApi.kt",
            r#"package com.demo.net
import retrofit2.http.GET

interface ArticleApi {
    @GET("articles")
    suspend fun fetchArticles(): List<String>
}
"#,
        ),
        (
            "src/ArticleViewModel.kt",
            r#"package com.demo.ui
import androidx.lifecycle.ViewModel
import androidx.compose.runtime.Composable

class ArticleViewModel : ViewModel() {
    fun load() {}
}

@Composable
fun ArticleListScreen() {}
"#,
        ),
        (
            "src/SpringAndKtor.kt",
            r#"package com.demo.server
import org.springframework.web.bind.annotation.RestController
import org.springframework.web.bind.annotation.RequestMapping
import org.springframework.web.bind.annotation.GetMapping
import io.ktor.server.routing.routing

@RestController
@RequestMapping("/api/v1")
class HealthController() {
    @GetMapping("/health")
    fun health(): String = "ok"
}

fun configureKtor() {
    routing {
        route("/ktor") {
            get("/ping") { }
        }
    }
}
"#,
        ),
    ]);
    assert!(has_route(&v, "SCREEN", "/ArticleListScreen"));
    assert!(has_route(&v, "GET", "/api/v1/health"), "{:#}", v["units"]);
    assert!(has_route(&v, "GET", "/ktor/ping"), "{:#}", v["units"]);
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "ArticleEntity" && u["role"]["category"] == "data"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "ArticleDao" && u["role"]["layer"] == "foundation"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "ArticleApi" && u["role"]["layer"] == "foundation"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "ArticleViewModel" && u["role"]["layer"] == "function"));
}

#[test]
fn swift_ios_macos_stack() {
    let v = analyze(&[
        (
            "Sources/App/FeedView.swift",
            r#"import SwiftUI
import Foundation
import SwiftData

@Model
final class FeedItem {
    var title: String = ""
}

final class FeedViewModel: ObservableObject {
    func refresh() {}
}

struct FeedView: View {
    var body: some View { Text("Hello") }
}

final class FeedClient {
    func fetch() async {
        URLSession.shared.data(from: url)
    }
}
"#,
        ),
    ]);
    assert!(has_route(&v, "SCREEN", "/FeedView"));
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "FeedItem" && u["role"]["category"] == "data"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "FeedViewModel" && u["role"]["layer"] == "function"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "FeedClient" && u["role"]["layer"] == "foundation"));
}

#[test]
fn csharp_aspnet_efcore_dapper() {
    let v = analyze(&[
        (
            "Controllers/ArticlesController.cs",
            r#"using Microsoft.AspNetCore.Mvc;
using Microsoft.EntityFrameworkCore;
using Dapper;

namespace Demo.Api;

public record ArticleDto(int Id, string Title);

public class AppDbContext : DbContext {
    public DbSet<ArticleDto> Articles { get; set; }
}

[ApiController]
[Route("api/[controller]")]
public class ArticlesController : ControllerBase {
    private readonly AppDbContext _context;

    [HttpGet]
    public void List() {
        _context.Articles.ToListAsync();
    }

    [HttpPost("import")]
    public void Import() {
        conn.QueryAsync("SELECT * FROM imported_articles");
    }
}
"#,
        ),
        (
            "Program.cs",
            r#"using Microsoft.AspNetCore.Builder;
var api = app.MapGroup("/minimal");
api.MapGet("/ping", () => "pong");
"#,
        ),
    ]);
    assert!(has_route(&v, "GET", "/api/articles"));
    assert!(has_route(&v, "POST", "/api/articles/import"));
    assert!(has_route(&v, "GET", "/minimal/ping"));
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "ArticleDto" && u["role"]["category"] == "data"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "AppDbContext" && u["role"]["layer"] == "foundation"));
}
