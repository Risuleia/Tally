use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

include!(concat!(env!("OUT_DIR"), "/icons_gen.rs"));

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ALL.iter().find(|(p, _)| *p == path).map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        if path.is_empty() || path == "icons" {
            Ok(ALL.iter().map(|(p, _)| SharedString::from(*p)).collect())
        } else {
            Ok(Vec::new())
        }
    }
}
