import javax.tools.*;
import com.sun.source.tree.*;
import com.sun.source.util.*;
import java.nio.file.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

// Syntax only. Do not execute project code or annotation processors.
class Declarations {
    public static void main(String[] args) throws Exception {
        var compiler = ToolProvider.getSystemJavaCompiler();
        var errors = new DiagnosticCollector<JavaFileObject>();
        try (var fm = compiler.getStandardFileManager(errors, null, StandardCharsets.UTF_8)) {
            var paths = Files.readAllLines(Path.of(args[0])).stream().map(Path::of).toList();
            var task = (JavacTask) compiler.getTask(null, fm, errors, List.of("-proc:none"), null,
                                                    fm.getJavaFileObjectsFromPaths(paths));
            var out = new PrintWriter(System.out, true, StandardCharsets.UTF_8);
            for (var cu : task.parse()) {
                String pkg = cu.getPackageName() == null ? "" : cu.getPackageName() + ".";
                for (var decl : cu.getTypeDecls())
                    if (decl instanceof ClassTree type) visit(out, pkg, type);
            }
            for (var d : errors.getDiagnostics())
                if (d.getKind() == Diagnostic.Kind.ERROR) throw new IllegalArgumentException(d.toString());
        }
    }
    static void visit(PrintWriter out, String prefix, ClassTree type) {
        String owner = prefix + type.getSimpleName();
        out.println(owner + "\t" + type.getKind());
        for (var member : type.getMembers()) {
            if (member instanceof ClassTree nested) visit(out, owner + ".", nested);
            if (member instanceof MethodTree m) {
                String name = m.getName().toString();
                if (name.equals("<init>")) name = type.getSimpleName().toString();
                var params = m.getParameters().stream()
                    .map(p -> p.getType().toString().replaceAll("\\s+", ""))
                    .collect(java.util.stream.Collectors.joining(","));
                out.println(owner + "#" + name + "(" + params + ")");
            }
        }
    }
}
