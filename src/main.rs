mod add;
mod app;
mod cli;
mod config;
mod edit;
mod executor;
mod fuzzy;
mod metadata;
mod path_complete;
mod usage;

use anyhow::Result;
use clap::Parser;

use cli::Cli;

fn main() -> Result<()> {
    let cli = Cli::parse();
    if cli::run_command(cli)? {
        return Ok(());
    }
    let mut app = app::App::new()?;
    app.run()
}