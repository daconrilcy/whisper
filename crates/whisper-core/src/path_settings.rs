use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PathField {
    Audio,
    Model,
    Destination,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StoredPaths {
    pub version: u8,
    pub audio_directory: Option<String>,
    #[serde(default)]
    pub audio_initial_directory: Option<String>,
    pub model_path: String,
    pub destination: String,
    #[serde(default)]
    pub microphone_id: Option<String>,
    #[serde(default)]
    pub gpu_device_id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_microphone_gains")]
    pub microphone_gains_db: std::collections::BTreeMap<String, i64>,
}

fn deserialize_microphone_gains<'de, D>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<String, i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values =
        <std::collections::BTreeMap<String, GainDbEntry> as serde::Deserialize>::deserialize(
            deserializer,
        )?;
    Ok(values
        .into_iter()
        .map(|(identity, value)| (identity, value.0))
        .collect())
}

struct GainDbEntry(i64);

impl<'de> serde::Deserialize<'de> for GainDbEntry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_any(GainDbEntryVisitor)
    }
}

struct GainDbEntryVisitor;

impl<'de> serde::de::Visitor<'de> for GainDbEntryVisitor {
    type Value = GainDbEntry;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an integer microphone gain")
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(GainDbEntry(value))
    }
    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(GainDbEntry(i64::try_from(value).unwrap_or(i64::MIN)))
    }
    fn visit_bool<E>(self, _value: bool) -> Result<Self::Value, E> {
        Ok(GainDbEntry(i64::MIN))
    }
    fn visit_f64<E>(self, _value: f64) -> Result<Self::Value, E> {
        Ok(GainDbEntry(i64::MIN))
    }
    fn visit_str<E>(self, _value: &str) -> Result<Self::Value, E> {
        Ok(GainDbEntry(i64::MIN))
    }
    fn visit_string<E>(self, _value: String) -> Result<Self::Value, E> {
        Ok(GainDbEntry(i64::MIN))
    }
    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(GainDbEntry(i64::MIN))
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(GainDbEntry(i64::MIN))
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::SeqAccess<'de>,
    {
        while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
        Ok(GainDbEntry(i64::MIN))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        while map
            .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
            .is_some()
        {}
        Ok(GainDbEntry(i64::MIN))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SaveStatus {
    NotSaved,
    Pending { revision: u64 },
    Saved { revision: u64 },
    Failed { revision: u64, error: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaveAcknowledgement {
    pub revision: u64,
    pub result: Result<(), String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupComputePreference {
    Auto,
    Cpu,
    Gpu,
    FollowProbe,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreferenceOrigin {
    Default,
    Explicit,
    Legacy,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LegacyModelPath {
    None,
    KnownTurbo(String),
    Unknown(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelPreferenceSnapshot {
    pub revision: u64,
    pub preferred_model: Option<crate::model_catalog::ModelId>,
    pub model_origin: PreferenceOrigin,
    pub startup_compute: StartupComputePreference,
    pub compute_origin: PreferenceOrigin,
    pub legacy_model_path: LegacyModelPath,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelPreferenceAcknowledgement {
    pub revision: u64,
    pub result: Result<(), String>,
}

pub trait ModelPreferencePort {
    fn load(&self) -> Result<Option<ModelPreferenceSnapshot>, String>;
    fn save(
        &mut self,
        revision: u64,
        preferred_model: Option<crate::model_catalog::ModelId>,
        model_origin: PreferenceOrigin,
        startup_compute: StartupComputePreference,
        compute_origin: PreferenceOrigin,
    ) -> ModelPreferenceAcknowledgement;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModelPreferenceSaveStatus {
    Saved { revision: u64 },
    Failed { revision: u64, error: String },
}

pub struct ModelPreferencesApp {
    port: Box<dyn ModelPreferencePort>,
    pub preferred_model: Option<crate::model_catalog::ModelId>,
    pub model_origin: PreferenceOrigin,
    pub startup_compute: StartupComputePreference,
    pub compute_origin: PreferenceOrigin,
    pub legacy_model_path: LegacyModelPath,
    revision: u64,
    status: Option<ModelPreferenceSaveStatus>,
}

impl ModelPreferencesApp {
    pub fn new(port: Box<dyn ModelPreferencePort>) -> Result<Self, String> {
        let loaded = port.load()?;
        let snapshot = loaded.unwrap_or(ModelPreferenceSnapshot {
            revision: 0,
            preferred_model: None,
            model_origin: PreferenceOrigin::Default,
            startup_compute: StartupComputePreference::Auto,
            compute_origin: PreferenceOrigin::Default,
            legacy_model_path: LegacyModelPath::None,
        });
        let preferred_model = snapshot.preferred_model;
        Ok(Self {
            port,
            preferred_model,
            model_origin: snapshot.model_origin,
            startup_compute: snapshot.startup_compute,
            compute_origin: snapshot.compute_origin,
            legacy_model_path: snapshot.legacy_model_path,
            revision: snapshot.revision,
            status: None,
        })
    }

    pub fn choose_model(&mut self, model: crate::model_catalog::ModelId) {
        self.preferred_model = Some(model);
        self.model_origin = PreferenceOrigin::Explicit;
        self.persist();
    }

    pub fn choose_startup_compute(&mut self, preference: StartupComputePreference) {
        self.startup_compute = preference;
        self.compute_origin = PreferenceOrigin::Explicit;
        self.persist();
    }

    pub fn save_status(&self) -> Option<&ModelPreferenceSaveStatus> {
        self.status.as_ref()
    }

    pub fn legacy_path_notice(&self) -> Option<String> {
        if self.preferred_model.is_some() {
            return None;
        }
        match &self.legacy_model_path {
            LegacyModelPath::Unknown(path) => Some(format!(
                "Chemin de modèle historique inconnu : {path}. Choisissez un modèle du catalogue avant de continuer."
            )),
            LegacyModelPath::None | LegacyModelPath::KnownTurbo(_) => None,
        }
    }

    fn persist(&mut self) {
        let Some(revision) = self.revision.checked_add(1) else {
            self.status = Some(ModelPreferenceSaveStatus::Failed {
                revision: self.revision,
                error: "compteur de révision épuisé".into(),
            });
            return;
        };
        let acknowledgement = self.port.save(
            revision,
            self.preferred_model,
            self.model_origin,
            self.startup_compute,
            self.compute_origin,
        );
        if acknowledgement.revision != revision {
            self.status = Some(ModelPreferenceSaveStatus::Failed {
                revision,
                error: "acquittement d'une autre révision".into(),
            });
            return;
        }
        self.revision = revision;
        self.status = Some(match acknowledgement.result {
            Ok(()) => ModelPreferenceSaveStatus::Saved { revision },
            Err(error) => ModelPreferenceSaveStatus::Failed { revision, error },
        });
    }
}

pub trait PathPort {
    fn load(&self) -> Result<Option<StoredPaths>, String>;
    fn save(&mut self, revision: u64, paths: StoredPaths) -> Result<(), String>;
    fn pick(&mut self, field: PathField, directory: &Path) -> Option<PathBuf>;
    fn exists(&self, path: &Path, field: PathField) -> bool;
    fn has_pending_save(&self) -> bool;
    fn poll_save_acknowledgement(&mut self) -> Option<SaveAcknowledgement>;
}

pub struct PathDefaults {
    pub audio_directory: String,
    pub model_path: String,
    pub destination: String,
}

pub struct NullPathPort;

impl PathPort for NullPathPort {
    fn load(&self) -> Result<Option<StoredPaths>, String> {
        Ok(None)
    }
    fn save(&mut self, _revision: u64, _paths: StoredPaths) -> Result<(), String> {
        Ok(())
    }
    fn pick(&mut self, _field: PathField, _directory: &Path) -> Option<PathBuf> {
        None
    }
    fn exists(&self, _path: &Path, _field: PathField) -> bool {
        false
    }
    fn has_pending_save(&self) -> bool {
        false
    }
    fn poll_save_acknowledgement(&mut self) -> Option<SaveAcknowledgement> {
        None
    }
}

pub struct PathSettingsApp {
    port: Box<dyn PathPort>,
    pub audio: String,
    pub model: String,
    pub destination: String,
    audio_directory: String,
    pub audio_initial_directory: String,
    saved: StoredPaths,
    notice: Option<String>,
    save_revision: u64,
    save_status: SaveStatus,
}

impl PathSettingsApp {
    pub fn with_defaults(defaults: PathDefaults) -> Self {
        Self::new(defaults, Box::new(NullPathPort))
    }

    pub fn new(defaults: PathDefaults, port: Box<dyn PathPort>) -> Self {
        let mut app = Self {
            audio: String::new(),
            model: defaults.model_path.clone(),
            destination: defaults.destination.clone(),
            audio_directory: defaults.audio_directory.clone(),
            audio_initial_directory: defaults.audio_directory.clone(),
            saved: StoredPaths {
                version: 3,
                audio_directory: Some(defaults.audio_directory.clone()),
                audio_initial_directory: Some(defaults.audio_directory.clone()),
                model_path: defaults.model_path.clone(),
                destination: defaults.destination.clone(),
                microphone_id: None,
                gpu_device_id: None,
                microphone_gains_db: std::collections::BTreeMap::new(),
            },
            port,
            notice: None,
            save_revision: 0,
            save_status: SaveStatus::NotSaved,
        };
        match app.port.load() {
            Ok(Some(saved)) if matches!(saved.version, 1 | 2 | 3) => app.restore(saved),
            Ok(Some(_)) => {
                app.notice = Some(
                    "Réglages des chemins incompatibles : valeurs par défaut utilisées.".into(),
                )
            }
            Ok(None) => {}
            Err(error) => {
                app.notice = Some(format!(
                    "Réglages des chemins illisibles : {error}. Valeurs par défaut utilisées."
                ))
            }
        }
        app
    }

    fn restore(&mut self, saved: StoredPaths) {
        let mut missing = Vec::new();
        let mut invalid_gains = 0_usize;
        let mut microphone_gains_db = std::collections::BTreeMap::new();
        for (identity, value) in &saved.microphone_gains_db {
            let valid = i8::try_from(*value)
                .ok()
                .and_then(|value| crate::microphone_level::GainDb::new(value).ok());
            if let Some(gain) = valid {
                microphone_gains_db.insert(identity.clone(), i64::from(gain.value()));
            } else {
                invalid_gains += 1;
            }
        }
        let last_audio_directory = saved.audio_directory.as_ref().filter(|directory| {
            self.port
                .exists(Path::new(directory), PathField::Destination)
        });
        if saved.audio_directory.is_some() && last_audio_directory.is_none() {
            missing.push("dossier du dernier audio");
        }
        let initial_audio_directory = saved.audio_initial_directory.as_ref().filter(|directory| {
            self.port
                .exists(Path::new(directory), PathField::Destination)
        });
        if saved.audio_initial_directory.is_some() && initial_audio_directory.is_none() {
            missing.push("dossier audio initial");
        }
        self.audio_directory = last_audio_directory
            .or(initial_audio_directory.clone())
            .cloned()
            .unwrap_or_else(|| self.audio_directory.clone());
        self.audio_initial_directory = initial_audio_directory
            .cloned()
            .unwrap_or_else(|| self.audio_initial_directory.clone());
        if self
            .port
            .exists(Path::new(&saved.model_path), PathField::Model)
        {
            self.model = saved.model_path;
        } else {
            missing.push("modèle local");
        }
        if self
            .port
            .exists(Path::new(&saved.destination), PathField::Destination)
        {
            self.destination = saved.destination;
        } else {
            missing.push("dossier des transcriptions");
        }
        let mut notices = Vec::new();
        if !missing.is_empty() {
            notices.push(format!(
                "Chemin mémorisé introuvable ({}) : valeur par défaut rétablie. Vérifiez le chemin avant de démarrer.",
                missing.join(", ")
            ));
        }
        if invalid_gains > 0 {
            notices.push(format!(
                "Gain microphone invalide neutralisé pour {invalid_gains} identité(s)."
            ));
        }
        self.notice = (!notices.is_empty()).then(|| notices.join(" "));
        self.saved = StoredPaths {
            version: 3,
            audio_directory: saved.audio_directory,
            audio_initial_directory: Some(self.audio_initial_directory.clone()),
            model_path: self.model.clone(),
            destination: self.destination.clone(),
            microphone_id: saved.microphone_id,
            gpu_device_id: saved.gpu_device_id,
            microphone_gains_db,
        };
    }

    pub fn browse(&mut self, field: PathField) {
        let current = match field {
            PathField::Audio => self.audio_directory.as_str(),
            PathField::Model => self.model.as_str(),
            PathField::Destination => self.destination.as_str(),
        };
        let initial = match field {
            PathField::Model => Path::new(current).parent().unwrap_or(Path::new("")),
            _ => Path::new(current),
        };
        let initial = initial
            .ancestors()
            .find(|path| self.port.exists(path, PathField::Destination))
            .unwrap_or(Path::new(""));
        let Some(selected) = self.port.pick(field, initial) else {
            return;
        };
        let Some(selected) = selected.to_str() else {
            self.notice = Some("Chemin Windows non représentable dans les champs actuels.".into());
            return;
        };
        if !self.port.exists(Path::new(selected), field) {
            self.notice = Some("Le chemin choisi est introuvable ou n'a pas le bon type.".into());
            return;
        }
        match field {
            PathField::Audio => {
                self.audio = selected.to_owned();
                if let Some(parent) = Path::new(selected).parent() {
                    self.audio_directory = parent.to_string_lossy().into_owned();
                    self.saved.audio_directory = Some(self.audio_directory.clone());
                }
            }
            PathField::Model => {
                self.model = selected.to_owned();
                self.saved.model_path = self.model.clone();
            }
            PathField::Destination => {
                self.destination = selected.to_owned();
                self.saved.destination = self.destination.clone();
            }
        }
        self.save();
    }

    pub fn commit_manual(&mut self, field: PathField) {
        let valid = match field {
            PathField::Audio => {
                let path = Path::new(self.audio.trim());
                if self.audio.trim().is_empty() {
                    true
                } else if self.port.exists(path, PathField::Audio) {
                    if let Some(parent) = path.parent() {
                        self.audio_directory = parent.to_string_lossy().into_owned();
                        self.saved.audio_directory = Some(self.audio_directory.clone());
                    }
                    true
                } else {
                    false
                }
            }
            PathField::Model => {
                if self
                    .port
                    .exists(Path::new(self.model.trim()), PathField::Model)
                {
                    self.saved.model_path = self.model.trim().to_owned();
                    true
                } else {
                    false
                }
            }
            PathField::Destination => {
                if self
                    .port
                    .exists(Path::new(self.destination.trim()), PathField::Destination)
                {
                    self.saved.destination = self.destination.trim().to_owned();
                    true
                } else {
                    false
                }
            }
        };
        if valid {
            self.save();
        }
    }

    pub fn commit_all(&mut self) {
        self.commit_audio_initial_directory();
        self.commit_manual(PathField::Audio);
        self.commit_manual(PathField::Model);
        self.commit_manual(PathField::Destination);
    }

    pub fn commit_audio_initial_directory(&mut self) {
        let directory = self.audio_initial_directory.trim();
        if self
            .port
            .exists(Path::new(directory), PathField::Destination)
        {
            self.saved.audio_initial_directory = Some(directory.to_owned());
            self.save();
        }
    }

    pub fn microphone_preference(&self) -> crate::microphone::MicrophoneChoice {
        match &self.saved.microphone_id {
            Some(id) => crate::microphone::MicrophoneChoice::Device(id.clone()),
            None => crate::microphone::MicrophoneChoice::WindowsDefault,
        }
    }

    pub fn set_microphone_preference(&mut self, choice: &crate::microphone::MicrophoneChoice) {
        self.saved.microphone_id = match choice {
            crate::microphone::MicrophoneChoice::WindowsDefault => None,
            crate::microphone::MicrophoneChoice::Device(id) => Some(id.clone()),
        };
        self.save();
    }

    pub fn microphone_gain(
        &self,
        identity: &crate::microphone_level::MicrophoneIdentity,
    ) -> crate::microphone_level::GainDb {
        self.saved
            .microphone_gains_db
            .get(identity.as_str())
            .and_then(|value| i8::try_from(*value).ok())
            .and_then(|value| crate::microphone_level::GainDb::new(value).ok())
            .unwrap_or(crate::microphone_level::GainDb::NEUTRAL)
    }

    pub fn set_microphone_gain(
        &mut self,
        identity: &crate::microphone_level::MicrophoneIdentity,
        gain: crate::microphone_level::GainDb,
    ) {
        if gain == crate::microphone_level::GainDb::NEUTRAL {
            self.saved.microphone_gains_db.remove(identity.as_str());
        } else {
            self.saved
                .microphone_gains_db
                .insert(identity.as_str().to_owned(), i64::from(gain.value()));
        }
        self.saved.version = 3;
        self.save();
    }

    pub fn gpu_preference(&self) -> Option<&str> {
        self.saved.gpu_device_id.as_deref()
    }

    pub fn set_gpu_preference(&mut self, identity: Option<String>) {
        self.saved.gpu_device_id = identity;
        self.save();
    }

    pub fn save_status(&self) -> &SaveStatus {
        &self.save_status
    }

    pub fn poll_notice(&mut self) -> Option<String> {
        let mut latest_notice = self.notice.take();
        while let Some(acknowledgement) = self.port.poll_save_acknowledgement() {
            if acknowledgement.revision != self.save_revision {
                continue;
            }
            match acknowledgement.result {
                Ok(()) => {
                    self.save_status = SaveStatus::Saved {
                        revision: acknowledgement.revision,
                    };
                }
                Err(error) => {
                    self.save_status = SaveStatus::Failed {
                        revision: acknowledgement.revision,
                        error: error.clone(),
                    };
                    latest_notice = Some(format!(
                        "Réglages utilisés, mais la révision {} n'a pas été mémorisée : {error}",
                        acknowledgement.revision
                    ));
                }
            }
        }
        latest_notice
    }

    pub fn has_pending_save(&self) -> bool {
        self.port.has_pending_save()
    }

    pub fn take_startup_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    fn save(&mut self) {
        let Some(revision) = self.save_revision.checked_add(1) else {
            self.save_status = SaveStatus::Failed {
                revision: self.save_revision,
                error: "compteur de révision épuisé".into(),
            };
            self.notice =
                Some("Réglages utilisés, mais non mémorisés : compteur de révision épuisé.".into());
            return;
        };
        self.save_revision = revision;
        match self.port.save(revision, self.saved.clone()) {
            Ok(()) => self.save_status = SaveStatus::Pending { revision },
            Err(error) => {
                self.save_status = SaveStatus::Failed {
                    revision,
                    error: error.clone(),
                };
                self.notice = Some(format!(
                    "Réglages utilisés, mais la révision {revision} n'a pas été mémorisée : {error}"
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests;
