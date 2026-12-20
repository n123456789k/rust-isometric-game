use web_time::Instant;

use ahash::{AHashMap, AHashSet};
use proto::wire::Reader;

use crate::ctx::{Bus, Ctx, Request};
use crate::module::{Host, Manifest, Module, ModuleDef};

struct Entry<H: Host> {
    manifest: Manifest,
    create: fn() -> Box<dyn Module<H>>,
    instance: Option<Box<dyn Module<H>>>,
    spent: f32,
    cost: f32,
}

const COST_SMOOTHING: f32 = 0.1;

#[derive(Debug, PartialEq, Eq)]
pub enum ModuleError {
    Unknown(String),
    Disabled(String),
    Cycle(String),
    Needed(String, Vec<&'static str>),
    NotReloadable(String),
}

impl std::fmt::Display for ModuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(n) => write!(f, "no module named {n}"),
            Self::Disabled(n) => write!(f, "module {n} is disabled"),
            Self::Cycle(n) => write!(f, "dependency cycle through {n}"),
            Self::Needed(n, by) => write!(f, "module {n} is needed by {}", by.join(", ")),
            Self::NotReloadable(n) => write!(f, "module {n} cannot be reloaded"),
        }
    }
}

impl std::error::Error for ModuleError {}

pub struct Modules<H: Host> {
    entries: Vec<Entry<H>>,
    by_name: AHashMap<&'static str, usize>,
    order: Vec<usize>,
    drawers: Vec<usize>,
    routes: AHashMap<&'static str, Vec<usize>>,
    disabled: AHashSet<String>,
    unrouted: AHashSet<String>,
    loading: Vec<usize>,
    pub bus: Bus<H>,
}

impl<H: Host> Default for Modules<H> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            by_name: AHashMap::new(),
            order: Vec::new(),
            drawers: Vec::new(),
            unrouted: AHashSet::new(),
            routes: AHashMap::new(),
            disabled: AHashSet::new(),
            loading: Vec::new(),
            bus: Bus::default(),
        }
    }
}

fn create<H: Host, M: ModuleDef<H>>() -> Box<dyn Module<H>> {
    Box::new(M::default())
}

impl<H: Host> Modules<H> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<M: ModuleDef<H>>(&mut self) -> &mut Self {
        let m = M::MANIFEST;
        assert!(!self.by_name.contains_key(m.name), "module {} registered twice", m.name);
        self.by_name.insert(m.name, self.entries.len());
        self.entries.push(Entry { manifest: m, create: create::<H, M>, instance: None, spent: 0.0, cost: 0.0 });
        self
    }

    pub fn configure(&mut self, text: &str) {
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if let Some((name, value)) = line.split_once('=') {
                let (name, value) = (name.trim(), value.trim());
                if matches!(value, "off" | "false" | "0") {
                    self.disabled.insert(name.to_string());
                } else {
                    self.disabled.remove(name);
                }
            }
        }
    }

    pub fn manifests(&self) -> impl Iterator<Item = (&Manifest, bool)> {
        self.entries.iter().map(|e| (&e.manifest, e.instance.is_some()))
    }

    pub fn is_loaded(&self, name: &str) -> bool {
        self.by_name.get(name).is_some_and(|&i| self.entries[i].instance.is_some())
    }

    pub fn autoload(&mut self, state: &mut H::State) {
        let mut list: Vec<usize> = (0..self.entries.len()).filter(|&i| self.entries[i].manifest.autoload).collect();
        list.sort_by_key(|&i| (self.entries[i].manifest.priority, i));
        for i in list {
            let name = self.entries[i].manifest.name;
            if self.disabled.contains(name) {
                continue;
            }
            if let Err(e) = self.load(state, name) {
                log::warn!("autoload: {e}");
            }
        }
        self.settle(state);
    }

    pub fn load(&mut self, state: &mut H::State, name: &str) -> Result<(), ModuleError> {
        let &i = self.by_name.get(name).ok_or_else(|| ModuleError::Unknown(name.into()))?;
        if self.entries[i].instance.is_some() {
            return Ok(());
        }
        if self.disabled.contains(name) {
            return Err(ModuleError::Disabled(name.into()));
        }
        if self.loading.contains(&i) {
            return Err(ModuleError::Cycle(name.into()));
        }
        self.loading.push(i);
        let manifest = self.entries[i].manifest;
        let deps = manifest.dependencies.iter().try_for_each(|d| self.load(state, d));
        self.loading.pop();
        deps?;

        let mut module = (self.entries[i].create)();
        module.load(&mut Ctx { state, bus: &mut self.bus, module: manifest.name });
        self.entries[i].instance = Some(module);
        self.order.push(i);
        self.rebuild();
        log::info!("loaded module {}", manifest.name);

        for later in manifest.load_later {
            if let Err(e) = self.load(state, later) {
                log::warn!("{}: load-later: {e}", manifest.name);
            }
        }
        Ok(())
    }

    fn dependents(&self, i: usize) -> Vec<&'static str> {
        let name = self.entries[i].manifest.name;
        self.order
            .iter()
            .filter(|&&j| self.entries[j].manifest.dependencies.contains(&name))
            .map(|&j| self.entries[j].manifest.name)
            .collect()
    }

    fn drop_instance(&mut self, state: &mut H::State, i: usize) {
        let name = self.entries[i].manifest.name;
        if let Some(mut module) = self.entries[i].instance.take() {
            module.unload(&mut Ctx { state, bus: &mut self.bus, module: name });
        }
        self.order.retain(|&j| j != i);
        log::info!("unloaded module {name}");
    }

    pub fn unload(&mut self, state: &mut H::State, name: &str) -> Result<(), ModuleError> {
        let &i = self.by_name.get(name).ok_or_else(|| ModuleError::Unknown(name.into()))?;
        if self.entries[i].instance.is_none() {
            return Ok(());
        }
        let needed = self.dependents(i);
        if !needed.is_empty() {
            return Err(ModuleError::Needed(name.into(), needed));
        }
        self.drop_instance(state, i);
        self.rebuild();
        Ok(())
    }

    pub fn reload(&mut self, state: &mut H::State, name: &str) -> Result<(), ModuleError> {
        let &i = self.by_name.get(name).ok_or_else(|| ModuleError::Unknown(name.into()))?;
        if !self.entries[i].manifest.reloadable {
            return Err(ModuleError::NotReloadable(name.into()));
        }
        self.unload(state, name)?;
        self.load(state, name)
    }

    pub fn unload_all(&mut self, state: &mut H::State) {
        while let Some(&i) = self.order.last() {
            self.drop_instance(state, i);
        }
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.routes.clear();
        for &i in &self.order {
            for p in self.entries[i].manifest.packets {
                self.routes.entry(p).or_default().push(i);
            }
        }
        self.drawers = self.order.clone();
        self.drawers.sort_by_key(|&i| self.entries[i].manifest.layer);
    }

    pub fn wants(&self, packet: &str) -> bool {
        self.routes.contains_key(packet)
    }

    pub fn packet(&mut self, state: &mut H::State, name: &str, body: &[u8]) {
        let Some(targets) = self.routes.get(name) else {
            if !self.unrouted.contains(name) {
                self.unrouted.insert(name.to_owned());
                log::warn!("unhandled packet {name}");
            }
            return;
        };
        for &i in targets {
            let entry = &mut self.entries[i];
            if let Some(m) = entry.instance.as_mut() {
                let start = Instant::now();
                m.packet(&mut Ctx { state, bus: &mut self.bus, module: entry.manifest.name }, name, &mut Reader::new(body));
                entry.spent += start.elapsed().as_secs_f32() * 1000.0;
            }
        }
        self.settle(state);
    }

    pub fn update(&mut self, state: &mut H::State, dt: f32) {
        self.bus.time += dt as f64;
        for &i in &self.order {
            let entry = &mut self.entries[i];
            if let Some(m) = entry.instance.as_mut() {
                let start = Instant::now();
                m.update(&mut Ctx { state, bus: &mut self.bus, module: entry.manifest.name }, dt);
                entry.spent += start.elapsed().as_secs_f32() * 1000.0;
            }
        }
        self.settle(state);
    }

    pub fn draw(&mut self, state: &mut H::State, out: &mut H::Output) {
        for &i in &self.drawers {
            let entry = &mut self.entries[i];
            if let Some(m) = entry.instance.as_mut() {
                let start = Instant::now();
                m.draw(&mut Ctx { state, bus: &mut self.bus, module: entry.manifest.name }, out);
                entry.spent += start.elapsed().as_secs_f32() * 1000.0;
            }
        }
        for entry in &mut self.entries {
            entry.cost += (entry.spent - entry.cost) * COST_SMOOTHING;
            entry.spent = 0.0;
        }
    }

    pub fn costs(&self) -> impl Iterator<Item = (&'static str, f32)> + '_ {
        self.entries.iter().filter(|e| e.instance.is_some()).map(|e| (e.manifest.name, e.cost))
    }

    pub fn emit(&mut self, state: &mut H::State, event: H::Event) {
        self.bus.events.push(event);
        self.settle(state);
    }

    fn settle(&mut self, state: &mut H::State) {
        for _ in 0..64 {
            if self.bus.events.is_empty() && self.bus.requests.is_empty() {
                return;
            }
            let events = std::mem::take(&mut self.bus.events);
            for event in &events {
                for &i in &self.order {
                    let entry = &mut self.entries[i];
                    if let Some(m) = entry.instance.as_mut() {
                        m.event(&mut Ctx { state, bus: &mut self.bus, module: entry.manifest.name }, event);
                    }
                }
            }
            for request in std::mem::take(&mut self.bus.requests) {
                let result = match request {
                    Request::Load(n) => self.load(state, n),
                    Request::Unload(n) => self.unload(state, n),
                    Request::Reload(n) => self.reload(state, n),
                };
                if let Err(e) = result {
                    log::warn!("module request: {e}");
                }
            }
        }
        log::warn!("events kept emitting more events; dropped the rest");
        self.bus.events.clear();
    }
}
