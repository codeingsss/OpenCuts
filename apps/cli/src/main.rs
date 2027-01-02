use anyhow::{Result, bail, ensure};
use opencuts_core::{Command, CommandRequest, CommandSpec, Project};
use opencuts_media::{Settings, Tools};
use opencuts_project::{load, save};
use std::path::Path;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = args.iter().map(String::as_str).collect::<Vec<_>>();
    match args.as_slice() {
        ["commands"] => println!("{}", serde_json::to_string_pretty(CommandSpec::all())?),
        ["codecs"] => println!("{}", Tools::discover()?.codecs()?),
        ["import", source, dest] => {
            let clip = Tools::discover()?.probe(Path::new(source))?;
            let p = Project::default().apply(Command::Append(clip))?;
            save(&p, Path::new(dest))?;
        }
        ["edit", src, cmd, dest] => save(
            &load(Path::new(src))?.apply(serde_json::from_str(cmd)?)?,
            Path::new(dest),
        )?,
        ["edit-id", src, id, arguments, dest] => {
            let request = CommandRequest {
                id: (*id).into(),
                args: serde_json::from_str(arguments)?,
            };
            let command = request.into_command()?;
            save(&load(Path::new(src))?.apply(command)?, Path::new(dest))?;
        }
        ["inspect", path] => println!("{}", serde_json::to_string_pretty(&load(Path::new(path))?)?),
        ["play", path] => {
            let p = load(Path::new(path))?;
            let tools = Tools::discover()?;
            for c in p.clips {
                ensure!(tools.play(&c)?.wait()?.success(), "Playback failed");
            }
        }
        ["render", path, config, dest] => {
            let settings: Settings = serde_json::from_slice(&std::fs::read(config)?)?;
            Tools::discover()?.render(&load(Path::new(path))?, &settings, Path::new(dest))?
        }
        ["export", path, encoder, dest] => {
            Tools::discover()?.export(&load(Path::new(path))?, encoder, Path::new(dest))?
        }
        _ => bail!(
            "commands | codecs | import VIDEO NEW.ocproject | inspect PROJECT | edit PROJECT JSON NEW.ocproject | edit-id PROJECT ID ARGS_JSON NEW.ocproject | play PROJECT | export PROJECT ENCODER NEW.mp4 | render PROJECT SETTINGS.json NEW.EXT"
        ),
    }
    Ok(())
}
