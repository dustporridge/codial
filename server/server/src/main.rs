mod acp;
mod contract;
mod http;
mod logging;
mod mcp;
mod spec;
use codial_application::{projects, query, relations, workspace};
use codial_infra::LocalStore;
use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use workspace::Workspace;

#[derive(Parser)]
#[command(version, about = "Codial native server (preview)")]
struct Cli {
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum ProjectCommand {
    List,
    Add {
        path: String,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, value_delimiter = ',')]
        stacks: Option<Vec<String>>,
    },
    Remove {
        id: String,
    },
}

#[derive(Subcommand)]
enum Command {
    /// Export the public HTTP contract without opening a workspace.
    Openapi,
    /// Manage project registrations without deleting source directories.
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Create workspace.json without overwriting an existing workspace.
    Init {
        #[arg(long = "project")]
        projects: Vec<PathBuf>,
    },
    Scan,
    Status,
    /// Export leak-free UnitClassifyInput v1 JSONL dataset for expert model evaluation/training.
    ExportClassify {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        labeled_only: bool,
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    Mcp {
        /// Only advertise and run read operations.
        #[arg(long)]
        read_only: bool,
        /// Tool exposure profile: all | classify | module | domain | dev.
        #[arg(long, default_value = "all")]
        profile: String,
    },
    Serve {
        #[arg(long, default_value_t = 3780)]
        port: u16,
        #[arg(long = "static", conflicts_with = "no_static")]
        web: Option<PathBuf>,
        #[arg(long)]
        no_static: bool,
        /// Disable mutations and scans for this process.
        #[arg(long)]
        read_only: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    logging::init();
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Command::Serve {
        port: 3780,
        web: None,
        no_static: false,
        read_only: false,
    });
    if matches!(command, Command::Openapi) {
        println!("{}", serde_json::to_string_pretty(&contract::describe())?);
        return Ok(());
    }
    let cwd = std::env::current_dir()?;
    let configured = std::env::var_os("CODIAL_WORKSPACE")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    let root = match (cli.root, configured) {
        (Some(dir), _) => std::path::absolute(dir)?,
        (None, _) if matches!(command, Command::Init { .. }) => cwd,
        (None, Some(dir)) => std::path::absolute(dir)?,
        (None, None) if cwd.join("codial/workspace.json").is_file() => cwd,
        (None, None)
            if matches!(
                command,
                Command::Scan
                    | Command::Project {
                        command: ProjectCommand::Add { .. } | ProjectCommand::Remove { .. },
                    }
            ) =>
        {
            anyhow::bail!(
                "当前目录没有工作区，请通过 --root 或 CODIAL_WORKSPACE 指定要修改的工作区"
            )
        }
        (None, None) => {
            if let Some(recent) = codial_application::registry::recent(&LocalStore)? {
                recent
            } else {
                let path = codial_infra::default_workspace()?;
                if matches!(
                    command,
                    Command::Serve {
                        read_only: false,
                        ..
                    }
                ) && !path.join("codial/workspace.json").try_exists()?
                {
                    workspace::init(&LocalStore, &path, &[])?;
                }
                path
            }
        }
    };
    if let Command::Init { projects } = &command {
        return workspace::init(&LocalStore, &root, projects);
    }
    let ws = Workspace::open(root, Arc::new(LocalStore))?;
    match command {
        Command::Openapi | Command::Init { .. } => unreachable!(),
        Command::Project { command } => {
            let updated = match command {
                ProjectCommand::List => ws,
                ProjectCommand::Add {
                    path,
                    id,
                    name,
                    stacks,
                } => ws.update_projects(projects::Change::Add(projects::AddProject {
                    path,
                    id,
                    name,
                    stacks,
                }))?,
                ProjectCommand::Remove { id } => {
                    ws.update_projects(projects::Change::Remove(projects::RemoveProject { id }))?
                }
            };
            println!("{}", serde_json::to_string(&updated.projects)?);
        }
        Command::Scan => println!("{}", ws.status(&ws.scan()?)),
        Command::Status => println!("{}", ws.status(&ws.load()?)),
        Command::ExportClassify {
            project,
            labeled_only,
            output,
        } => {
            let data = ws.load()?;
            let jsonl = codial_application::classify::export_jsonl(
                &data,
                project.as_deref(),
                labeled_only,
            )?;
            if let Some(path) = output {
                std::fs::write(&path, &jsonl)?;
                eprintln!(
                    "Exported {} samples to {}",
                    jsonl.lines().count(),
                    path.display()
                );
            } else {
                print!("{jsonl}");
            }
        }
        Command::Serve {
            port,
            web,
            read_only,
            ..
        } => http::serve(ws, port, web, read_only).await?,
        Command::Mcp { read_only, profile } => {
            mcp::run(&ws, read_only, mcp::Profile::parse(&profile))?
        }
    }
    Ok(())
}
