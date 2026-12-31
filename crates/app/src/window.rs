//! The settings window. Changes apply at once and are saved shortly after.
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Button, Color32, RichText, ScrollArea, Slider, Ui};
use feedback::{Config, Held, Preview, Weapon};

use crate::shared::{self, CONFIG, PREVIEW, START_GAME, STATUS, lock, log};

const GREEN: Color32 = Color32::from_rgb(80, 180, 100);
const AMBER: Color32 = Color32::from_rgb(220, 160, 50);

pub struct Window {
    config: Config,
    path: PathBuf,
    unsaved_since: Option<Instant>,
}

impl Window {
    pub fn new(config: Config, path: PathBuf) -> Self {
        Self { config, path, unsaved_since: None }
    }

    fn save(&mut self) {
        if self.unsaved_since.take().is_some()
            && let Err(e) = crate::save_config(&self.path, &self.config)
        {
            log(format!("Couldn't save settings: {e}"));
        }
    }

    fn contents(&mut self, ui: &mut Ui) {
        status(ui, &self.config);
        ui.separator();

        ui.horizontal(|ui| {
            ui.label("Presets:");
            for (name, strength) in [("Subtle", 0.6), ("Normal", 1.0), ("Strong", 1.4)] {
                if ui.button(name).on_hover_text("Sets both overall strengths").clicked() {
                    self.config.trigger_strength = strength;
                    self.config.rumble_strength = strength;
                }
            }
            if ui.button("Reset all").clicked() {
                self.config = Config {
                    virtual_pad: self.config.virtual_pad,
                    game_path: std::mem::take(&mut self.config.game_path),
                    ..Config::default()
                };
            }
        });

        let c = &mut self.config;
        ui.add_space(6.0);
        ui.heading("Adaptive triggers");
        strength(ui, "Overall", &mut c.trigger_strength);
        strength(ui, "R2 (attacks)", &mut c.r2_strength);
        strength(ui, "L2 (skill, shield, aim)", &mut c.l2_strength);
        ui.horizontal_wrapped(|ui| {
            ui.label("Feel for 10 seconds:");
            for (name, weapon, weight) in [
                ("Dagger", Weapon::Melee, 1.5),
                ("Greatsword", Weapon::Melee, 11.5),
                ("Colossal", Weapon::Melee, 23.0),
                ("Bow", Weapon::Bow, 4.0),
                ("Greatbow", Weapon::Greatbow, 9.0),
                ("Crossbow", Weapon::Crossbow, 4.5),
                ("Staff", Weapon::Catalyst, 3.0),
            ] {
                test(ui, name, Preview::Hold(Held { weapon, weight }));
            }
        });

        ui.add_space(6.0);
        ui.heading("Vibration");
        ui.checkbox(&mut c.detailed_haptics, "Detailed haptics (USB only)")
            .on_hover_text("Separate left and right effects. Turn off for plain rumble.");
        strength(ui, "Overall", &mut c.rumble_strength);
        for (name, value, tests) in [
            ("Attacks", &mut c.attack_rumble, &[("Light", Preview::LightAttack), ("Heavy", Preview::HeavyAttack)][..]),
            ("Charging R2", &mut c.charge_rumble, &[("Test", Preview::ChargedAttack)]),
            ("Taking damage", &mut c.damage_rumble, &[("Test", Preview::Hurt)]),
            ("Rolling", &mut c.roll_rumble, &[("Test", Preview::Roll)]),
            ("Footsteps and jumps", &mut c.movement_rumble, &[("Test", Preview::Running)]),
            ("Riding Torrent", &mut c.mount_rumble, &[("Test", Preview::Riding)]),
            ("Low-health heartbeat", &mut c.heartbeat_rumble, &[("Test", Preview::LowHealth)]),
        ] {
            ui.horizontal(|ui| {
                strength(ui, name, value);
                for &(label, preview) in tests {
                    test(ui, label, preview);
                }
            });
        }
        strength(ui, "Game's own vibration", &mut c.game_vibration_strength);
        ui.weak("Not affected by Overall. Also needs Vibration turned up in the game's options.");

        ui.add_space(6.0);
        ui.heading("Light bar");
        ui.horizontal(|ui| {
            ui.checkbox(&mut c.health_light, "Show health (green to red)");
            test(ui, "Test", Preview::Health);
        });

        ui.checkbox(&mut c.playstation_icons, "PlayStation button icons in the game")
            .on_hover_text("Takes effect the next time this app starts the game. Offline play only.");

        ui.add_space(6.0);
        ui.collapsing("Advanced", |ui| {
            ui.label("Game to start automatically (leave empty for none):");
            ui.text_edit_singleline(&mut c.game_path);
            ui.checkbox(&mut c.virtual_pad, "Act as an Xbox controller and hide the DualSense")
                .on_hover_text("Turn off only if you use Steam Input or DS4Windows instead");
            ui.weak("This checkbox takes effect the next time you open the app.");
        });
        ui.collapsing("Messages", |ui| {
            for line in shared::log_lines() {
                ui.label(line);
            }
        });
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let before = self.config.clone();
        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.contents(ui));
        });
        if self.config != before {
            *lock(&CONFIG) = Some(self.config.clone());
            self.unsaved_since = Some(Instant::now());
        }
        // Wait for a pause, rather than saving on every step of a drag.
        if self.unsaved_since.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) {
            self.save();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.save();
    }
}

fn status(ui: &mut Ui, config: &Config) {
    let status = lock(&STATUS).clone();
    ui.horizontal(|ui| {
        match status.controller {
            Some(kind) => {
                let haptics = if status.detailed_haptics { ", detailed haptics" } else { "" };
                ui.colored_label(GREEN, format!("Controller: {kind}{haptics}"))
            }
            None => ui.colored_label(AMBER, "Controller: not connected"),
        };
        ui.separator();
        if status.game_running {
            ui.colored_label(GREEN, "Game: running");
        } else {
            ui.colored_label(AMBER, "Game: not running");
            let start = Button::new("Start game");
            if ui.add_enabled(!config.game_path.trim().is_empty(), start).clicked() {
                START_GAME.store(true, Ordering::Relaxed);
            }
        }
    });
    ui.label(match status.player {
        None => RichText::new("No character loaded").weak(),
        Some(p) => RichText::new(format!(
            "HP {}/{}   Stamina {}/{}   {:?}, weight {:.1}",
            p.hp, p.max_hp, p.stamina, p.max_stamina, p.main.weapon, p.main.weight
        )),
    });
}

fn strength(ui: &mut Ui, name: &str, value: &mut f32) {
    ui.horizontal(|ui| {
        ui.add_sized([150.0, 18.0], egui::Label::new(name).halign(egui::Align::Min));
        ui.add(
            Slider::new(value, 0.0..=2.0)
                .step_by(0.05)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                .custom_parser(|s| s.trim().trim_end_matches('%').parse::<f64>().ok().map(|v| v / 100.0)),
        );
    });
}

fn test(ui: &mut Ui, name: &str, preview: Preview) {
    if ui.button(name).clicked() {
        *lock(&PREVIEW) = Some((preview, Instant::now()));
    }
}
