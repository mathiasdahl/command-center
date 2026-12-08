mod add;
mod app;
mod cli;
mod config;
mod executor;
mod fuzzy;
mod metadata;
mod path_complete;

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