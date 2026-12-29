// draws the setup screens without a window, for --setup with --snapshot or --bench

use super::intro::LOADING;
use super::phone::{Found, Stage as Progress};
use super::install::Places;
use super::install_page::InstallPage;
use super::screens::{Page, Screens, Start};
use super::{begin_scene, unit_for, WINDOW_HEIGHT, WINDOW_WIDTH};
use crate::gfx::{Gpu, GpuPrefs, Renderer, Scene, TextSystem};
use crate::importer::Place;
use crate::ui::Ui;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Stage {
    gpu: Gpu,
    renderer: Renderer,
    text: TextSystem,
    scene: Scene,
    ui: Ui,
    screens: Screens,
    size: (u32, u32),
}

impl Stage {
    fn draw(&mut self, time: f32) {
        self.screens.pump(&self.gpu, &mut self.renderer, time);
        begin_scene(&mut self.scene, self.size.0, self.size.1);
        self.ui.begin(time, 1.0 / 60.0);
        self.screens.draw(&mut self.ui, &mut self.scene, &mut self.text, time);
        self.ui.end();
        self.renderer.render(&self.gpu, &mut self.scene, &mut self.text, self.size.0, self.size.1, None);
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
}

pub(super) fn run(args: &[String], gpu_prefs: &GpuPrefs) -> Result<(), String> {
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let number = |name: &str, default: f32| value(name).and_then(|v| v.parse().ok()).unwrap_or(default);
    let scale = number("--scale", 2.0);
    let size = ((WINDOW_WIDTH * scale) as u32, (WINDOW_HEIGHT * scale) as u32);

    let gpu = Gpu::open_headless(gpu_prefs)?;
    let text = TextSystem::new();
    let mut renderer = Renderer::new(&gpu, &text);
    let screens = Screens::new(&gpu, &mut renderer, unit_for(size.0, size.1), Arc::new(|| {}), Start::Opening)?;
    let mut stage = Stage { gpu, renderer, text, scene: Scene::new(), ui: Ui::new(), screens, size };
    wait_for_art(&mut stage, 0.0)?;

    // with --page the time counts from that page coming in, without it from the very start
    let page = value("--page").map(|name| Page::named(name).ok_or("The pages are welcome, install, title, sync, import, accounts, profile, done, remove and removed.")).transpose()?;
    let time = page.map_or(0.0, |page| open_page(&mut stage, page, args)) + number("--time", 4.5);
    // loading always ends on the dot here, so a given --time is the same picture every run
    if time >= LOADING {
        stage.draw(LOADING);
    }
    stage.draw(time);
    wait_for_art(&mut stage, time)?;
    stage.draw(time);

    if let Some(frames) = value("--bench").and_then(|v| v.parse::<u32>().ok()) {
        bench(&mut stage, time, frames.max(1));
    }
    if let Some(path) = value("--snapshot") {
        let (width, height, pixels) = stage.renderer.read_pixels(&stage.gpu).ok_or("The frame couldn't be read back.")?;
        image::save_buffer(path, &pixels, width, height, image::ColorType::Rgba8).map_err(|e| format!("Couldn't save {path} ({e})."))?;
        println!("saved {path} ({width}x{height})");
    }
    Ok(())
}

// plays the opening up to a page and hands back when it came in, with made up phones since nothing real is searched for here
fn open_page(stage: &mut Stage, page: Page, args: &[String]) -> f32 {
    stage.draw(LOADING);
    let welcome = stage.screens.welcome_at().unwrap_or(LOADING);
    stage.draw(welcome);
    let phones = args.iter().position(|a| a == "--phones").and_then(|i| args.get(i + 1)).and_then(|n| n.parse().ok()).unwrap_or(1);
    let names = ["Redmi 23 Pro 5G Max", "Pixel 11", "Galaxy S27"];
    stage.screens.phone.found = names.iter().take(phones).map(|name| Found { id: name.to_string(), name: name.to_string() }).collect();
    if args.iter().any(|a| a == "--syncing") {
        stage.screens.phone.stage = Progress::Syncing { id: names[0].into(), name: names[0].into() };
    }
    if let Some(name) = args.iter().position(|a| a == "--place").and_then(|i| args.get(i + 1)) {
        let place = Place::ALL.into_iter().find(|place| place.name().eq_ignore_ascii_case(name));
        stage.screens.accounts.open(place.unwrap_or(Place::Files));
    }
    if page == Page::Install {
        let places = Places { app: r"C:\Users\you\AppData\Local\Programs\Mochy Desktop".into(), data: r"C:\Users\you\AppData\Roaming\Mochy".into() };
        let mut install = InstallPage::new(places);
        install.has_library = args.iter().any(|a| a == "--library");
        stage.screens.install = Some(install);
    }
    if page == Page::Welcome {
        return welcome;
    }
    stage.screens.go(page, welcome + 2.0);
    welcome + 2.0
}

fn wait_for_art(stage: &mut Stage, time: f32) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !stage.screens.pump(&stage.gpu, &mut stage.renderer, time) {
        if Instant::now() > deadline {
            return Err("The setup art never finished loading.".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

// plays on from time at 60 frames a second, and says how long a frame takes on average and at worst
fn bench(stage: &mut Stage, time: f32, frames: u32) {
    let (mut total, mut worst) = (0.0f64, 0.0f64);
    for i in 0..frames {
        let start = Instant::now();
        stage.draw(time + i as f32 / 60.0);
        let took = start.elapsed().as_secs_f64() * 1000.0;
        total += took;
        worst = worst.max(took);
    }
    println!("{frames} setup frames at {}x{}: {:.2} ms each, {worst:.2} ms at worst", stage.size.0, stage.size.1, total / f64::from(frames));
}
