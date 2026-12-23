//! `greycard baselines`: where a body's raws open, learned from the
//! user's own raws and the DNGs Adobe DNG Converter made of them.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use greycard_edit::learned::{self, Learned};
use greycard_edit_io::learn::{self, Step};

/// The baselines subcommand: each DNG among `paths` read against its
/// raw and said as it is done, then what they teach, body by body and
/// ISO by ISO, and the user's file written only when asked.
pub(crate) fn baselines(paths: &[PathBuf], write: bool) -> Result<()> {
    if paths.is_empty() {
        anyhow::bail!("give raws and their DNGs, or the folders they are in");
    }
    let store = learned::store_path().context("finding greycard's settings folder")?;
    let read = || Learned::read(&store).with_context(|| format!("reading {}", store.display()));
    // One that will not read is said before the long part, not after.
    read()?;
    let lessons = learn::learn_from(paths, &AtomicBool::new(false), |step| {
        let Step::Read(read) = step else { return };
        match &read.result {
            Ok(pair) => println!(
                "read          {}: {} at ISO {}, {:+.2}",
                read.dng.display(),
                pair.camera,
                pair.iso,
                pair.zero
            ),
            Err(why) => println!("refused       {}: {why}", read.dng.display()),
        }
    })
    .context("reading the folders")?;
    for l in &lessons {
        let of = format!("{} at ISO {}", l.camera, l.iso);
        match &l.zero {
            Ok(zero) => println!(
                "learned       {of}: opens at {zero:+.2} stops, {:+.2} from its body's {:+.2} ({} DNG)",
                zero - l.body,
                l.body,
                l.pairs
            ),
            Err((low, high)) => {
                println!(
                    "not learned   {of}: its DNGs disagree, {low:.2} to {high:.2}; \
                     a number kept before stays"
                )
            }
        }
    }
    // As it is now: the editor may have learned or cleared meanwhile.
    let mut known = read()?;
    let changed = learn::keep(&lessons, &mut known);
    if !write {
        println!("a dry run; --write keeps {changed} in {}", store.display());
    } else if changed == 0 {
        println!("nothing new for {}", store.display());
    } else {
        known
            .write(&store)
            .with_context(|| format!("writing {}", store.display()))?;
        println!("kept {changed} in {}", store.display());
    }
    Ok(())
}
