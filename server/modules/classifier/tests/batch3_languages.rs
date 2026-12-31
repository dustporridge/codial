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
fn dart_flutter_bloc_dio_storage() {
    let v = analyze(&[
        (
            "pubspec.yaml",
            "name: demo\ndependencies:\n  flutter:\n    sdk: flutter\n  go_router: ^14.0.0\n  flutter_bloc: ^8.1.0\n  dio: ^5.0.0\n  sqflite: ^2.3.0\n",
        ),
        (
            "lib/router.dart",
            r#"import 'package:go_router/go_router.dart';
final router = GoRouter(routes: [
  GoRoute(
    path: '/todos',
    builder: (ctx, state) => TodosPage(),
  ),
]);
"#,
        ),
        (
            "lib/todos_page.dart",
            r#"import 'package:flutter/material.dart';
class TodosPage extends StatelessWidget {
  Widget build(BuildContext context) { return Container(); }
}
class TodosCubit extends Cubit<int> {
  void load() {}
}
class TodosApi {
  Future<void> fetch() async {
    dio.get('/api/todos');
  }
}
"#,
        ),
    ]);
    assert!(has_route(&v, "SCREEN", "/todos"));
    assert!(has_route(&v, "SCREEN", "/TodosPage"));
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "TodosCubit" && u["role"]["layer"] == "function"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "TodosApi" && u["role"]["layer"] == "foundation"));
}

#[test]
fn php_laravel_and_symfony() {
    let v = analyze(&[
        (
            "composer.json",
            r#"{"require":{"laravel/framework":"^11.0","symfony/routing":"^7.0","doctrine/orm":"^3.0"}}"#,
        ),
        (
            "app/Models/Article.php",
            r#"<?php
namespace App\Models;
use Illuminate\Database\Eloquent\Model;
class Article extends Model {}
"#,
        ),
        (
            "app/Http/Controllers/ArticleController.php",
            r#"<?php
namespace App\Http\Controllers;
use App\Models\Article;
class ArticleController {
    public function index() {
        return Article::all();
    }
}
"#,
        ),
        (
            "routes/api.php",
            r#"<?php
use Illuminate\Support\Facades\Route;
use App\Http\Controllers\ArticleController;
Route::get('/articles', [ArticleController::class, 'index']);
"#,
        ),
        (
            "src/Controller/HealthController.php",
            r#"<?php
namespace App\Controller;
use Symfony\Component\Routing\Attribute\Route;
#[Route('/sym')]
class HealthController {
    #[Route('/ping', methods: ['GET'])]
    public function ping() { return 'pong'; }
}
"#,
        ),
    ]);
    assert!(has_route(&v, "GET", "/articles"));
    assert!(has_route(&v, "GET", "/sym/ping"));
    let units = v["units"].as_array().unwrap();
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "Article" && u["role"]["category"] == "data"));
    assert!(units
        .iter()
        .any(|u| u["symbol"] == "ArticleController" && !u["tables"].as_array().unwrap().is_empty()));
}
