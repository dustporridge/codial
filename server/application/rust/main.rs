mod http;
mod mcp;
mod projects;
mod query;
mod relations;
mod workspace;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use workspace::Workspace;

#[derive(Parser)]
#[command(version, about = "Codial native server (preview)")]
struct Cli {
    #[arg(long, default_value = ".", global = true)]
    root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum ProjectCommand {
    List,
    Add(projects::AddProject),
    Remove(projects::RemoveProject),
}

#[derive(Subcommand)]
enum Command {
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
    Mcp,
    Serve {
        #[arg(long, default_value_t = 3780)]
        port: u16,
        #[arg(long = "static", conflicts_with = "no_static")]
        web: Option<PathBuf>,
        #[arg(long)]
        no_static: bool,
        /// Only read codial.db and disable scanning.
        #[arg(long)]
        original: bool,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = std::path::absolute(cli.root)?;
    if let Command::Init { projects } = &cli.command {
        return workspace::init(&root, projects);
    }
    let ws = Workspace::open(root)?;
    match cli.command {
        Command::Init { .. } => unreachable!(),
        Command::Project { command } => {
            let updated = match command {
                ProjectCommand::List => ws,
                ProjectCommand::Add(input) => ws.update_projects(projects::Change::Add(input))?,
                ProjectCommand::Remove(input) => {
                    ws.update_projects(projects::Change::Remove(input))?
                }
            };
            println!("{}", serde_json::to_string(&updated.projects)?);
        }
        Command::Scan => println!("{}", ws.status(&ws.scan()?)),
        Command::Status => println!("{}", ws.status(&ws.load(false)?)),
        Command::Serve {
            port,
            web,
            original,
            ..
        } => http::serve(ws, port, web, original).await?,
        Command::Mcp => mcp::run(&ws)?,
    }
    Ok(())
}
