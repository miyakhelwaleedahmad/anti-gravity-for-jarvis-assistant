//! A look at the PC for JARVIS itself (`core/worldState.ts`): the same reading as
//! that of the tools, without a call of one. It only looks.

use std::sync::Arc;

use jarvis_base::settings::Settings;
use jarvis_base::stop::Stop;
use jarvis_guard::Guard;
use serde_json::{Value, json};

use crate::browser::Browser;
use crate::looks::{Pc, machine_now};
use crate::{git, own, ports};

pub struct Glance {
    pub pc: Arc<dyn Pc>,
    pub browser: Arc<Browser>,
    pub guard: Arc<Guard>,
    pub settings: Settings,
}

impl Glance {
    /// # Errors
    /// Windows does not say.
    pub async fn system(&self) -> Result<Value, String> {
        let now = machine_now(&self.pc).await.map_err(|why| why.to_string())?;
        serde_json::to_value(now).map_err(|why| why.to_string())
    }

    /// The program in front and all that are open. Not read is told as that.
    pub async fn apps(&self) -> Value {
        match own::windows(&self.pc).await {
            Ok((front, all)) => json!({"activeWindow": front, "openApps": all}),
            Err(why) => json!({"activeWindow": null, "openApps": [], "unavailable": why}),
        }
    }

    /// JARVIS's own Chrome.
    pub async fn browser(&self) -> Value {
        own::chrome(&self.browser).await
    }

    /// The servers and the projects.
    pub async fn development(&self, stop: &Stop) -> Value {
        let ports = ports::watched(&self.settings);
        let roots = jarvis_guard::projects::roots(&self.guard.files(), &self.settings);
        let (ports, projects) = tokio::join!(ports::look(&ports), git::projects(&roots, stop));
        json!({"ports": ports, "repositories": projects})
    }
}
