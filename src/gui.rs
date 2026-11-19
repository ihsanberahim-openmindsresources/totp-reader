use crate::qr::scan_qr_from_file;
use crate::storage::{load_accounts, save_accounts};
use crate::totp::{Algorithm, TotpAccount};
use arboard::Clipboard;
use eframe::egui;
use std::time::{Duration, Instant};

pub struct TotpApp {
    accounts: Vec<TotpAccount>,
    status_message: Option<(String, Instant, egui::Color32)>,
    copied_account_id: Option<(String, Instant)>,
    show_add_dialog: bool,
    manual_issuer: String,
    manual_account: String,
    manual_secret: String,
    search_query: String,
    account_to_delete: Option<String>,
}

impl TotpApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let accounts = load_accounts();
        Self {
            accounts,
            status_message: None,
            copied_account_id: None,
            show_add_dialog: false,
            manual_issuer: String::new(),
            manual_account: String::new(),
            manual_secret: String::new(),
            search_query: String::new(),
            account_to_delete: None,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, color: egui::Color32) {
        self.status_message = Some((msg.into(), Instant::now(), color));
    }

    fn copy_to_clipboard(&mut self, text: &str, account_id: &str, ctx: &egui::Context) {
        // egui clipboard
        ctx.output_mut(|o| o.copied_text = text.to_string());

        // Also system arboard clipboard for maximum reliability
        if let Ok(mut cb) = Clipboard::new() {
            let _ = cb.set_text(text);
        }

        self.copied_account_id = Some((account_id.to_string(), Instant::now()));
        self.set_status(format!("Copied code {} to clipboard", text), egui::Color32::from_rgb(52, 211, 153));
    }

    fn scan_file_path(&mut self, path: &str) {
        match scan_qr_from_file(path) {
            Ok(otpauth) => match TotpAccount::from_otpauth_url(&otpauth) {
                Ok(new_acc) => {
                    let name = format!("{} ({})", new_acc.issuer, new_acc.account_name);
                    if let Some(existing) = self.accounts.iter_mut().find(|a| a.secret == new_acc.secret) {
                        existing.issuer = new_acc.issuer.clone();
                        existing.account_name = new_acc.account_name.clone();
                        self.set_status(format!("Updated account: {}", name), egui::Color32::from_rgb(96, 165, 250));
                    } else {
                        self.accounts.push(new_acc);
                        self.set_status(format!("Added account: {}", name), egui::Color32::from_rgb(52, 211, 153));
                    }
                    let _ = save_accounts(&self.accounts);
                }
                Err(e) => {
                    self.set_status(format!("Invalid TOTP URL: {e}"), egui::Color32::from_rgb(248, 113, 113));
                }
            },
            Err(e) => {
                self.set_status(format!("QR scan error: {e}"), egui::Color32::from_rgb(248, 113, 113));
            }
        }
    }
}

impl eframe::App for TotpApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Smooth refresh for the timer
        ctx.request_repaint_after(Duration::from_millis(250));

        // Clean up expired status message (3 seconds)
        if let Some((_, time, _)) = self.status_message {
            if time.elapsed() > Duration::from_secs(3) {
                self.status_message = None;
            }
        }

        // Clean up copied state after 2 seconds
        if let Some((_, time)) = self.copied_account_id.as_ref() {
            if time.elapsed() > Duration::from_secs(2) {
                self.copied_account_id = None;
            }
        }

        // Delete account if requested
        if let Some(ref id_to_delete) = self.account_to_delete.clone() {
            self.accounts.retain(|a| &a.id != id_to_delete);
            let _ = save_accounts(&self.accounts);
            self.account_to_delete = None;
            self.set_status("Account removed", egui::Color32::from_rgb(248, 113, 113));
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            // Header bar
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("🔐 Authenticator").strong().size(20.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(egui::RichText::new("➕ Add Secret").strong()).clicked() {
                        self.show_add_dialog = !self.show_add_dialog;
                    }

                    if ui.button("📁 Scan QR...").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Image Files", &["png", "jpg", "jpeg", "bmp", "webp"])
                            .pick_file()
                        {
                            if let Some(p_str) = path.to_str() {
                                self.scan_file_path(p_str);
                            }
                        }
                    }

                    if ui.button("⚡ Install CLI").on_hover_text("Install CLI to PATH & register Agent Skills for AI agents").clicked() {
                        match crate::installer::perform_full_installation() {
                            Ok(msg) => {
                                self.set_status(format!("✓ {}", msg), egui::Color32::from_rgb(52, 211, 153));
                            }
                            Err(e) => {
                                self.set_status(format!("Installation failed: {e}"), egui::Color32::from_rgb(248, 113, 113));
                            }
                        }
                    }
                });
            });

            ui.add_space(8.0);

            // Status notification bar (shown for errors/alerts or actions)
            if let Some((ref msg, _, color)) = self.status_message {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(msg).color(color).strong().size(13.0));
                });
                ui.add_space(6.0);
            }

            // Manual Add Dialog
            if self.show_add_dialog {
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(26, 32, 44))
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.heading(egui::RichText::new("Add Account Manually").size(15.0));
                        ui.add_space(6.0);

                        egui::Grid::new("manual_add_grid")
                            .num_columns(2)
                            .spacing([10.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Issuer:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.manual_issuer)
                                        .hint_text("e.g. Google, GitHub")
                                        .desired_width(240.0),
                                );
                                ui.end_row();

                                ui.label("Account:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.manual_account)
                                        .hint_text("e.g. user@email.com")
                                        .desired_width(240.0),
                                );
                                ui.end_row();

                                ui.label("Secret Key:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.manual_secret)
                                        .hint_text("Base32 Secret Key")
                                        .desired_width(240.0),
                                );
                                ui.end_row();
                            });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button(egui::RichText::new("Save Account").strong().color(egui::Color32::from_rgb(52, 211, 153))).clicked() {
                                if self.manual_secret.trim().is_empty() {
                                    self.set_status("Secret cannot be empty", egui::Color32::from_rgb(248, 113, 113));
                                } else {
                                    let iss = if self.manual_issuer.trim().is_empty() { "Authenticator" } else { self.manual_issuer.trim() };
                                    let acc = if self.manual_account.trim().is_empty() { "Account" } else { self.manual_account.trim() };
                                    match TotpAccount::new(iss, acc, &self.manual_secret, 6, 30, Algorithm::SHA1) {
                                        Ok(new_acc) => {
                                            self.accounts.push(new_acc);
                                            let _ = save_accounts(&self.accounts);
                                            self.set_status("Account added successfully!", egui::Color32::from_rgb(52, 211, 153));
                                            self.manual_issuer.clear();
                                            self.manual_account.clear();
                                            self.manual_secret.clear();
                                            self.show_add_dialog = false;
                                        }
                                        Err(e) => {
                                            self.set_status(format!("Error: {e}"), egui::Color32::from_rgb(248, 113, 113));
                                        }
                                    }
                                }
                            }

                            if ui.button("Cancel").clicked() {
                                self.show_add_dialog = false;
                            }
                        });
                    });
                ui.add_space(8.0);
            }

            // Search filter
            if !self.accounts.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("🔍").size(14.0));
                    let search_response = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Filter accounts...")
                            .desired_width(220.0),
                    );
                    if !self.search_query.is_empty() && ui.small_button("✖").clicked() {
                        self.search_query.clear();
                    }
                    if self.search_query.is_empty() && search_response.hovered() {
                        search_response.on_hover_text("Type to search issuer or account name");
                    }
                });
                ui.add_space(6.0);
            }

            // Account List
            egui::ScrollArea::vertical().show(ui, |ui| {
                if self.accounts.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("No accounts yet").size(16.0).weak());
                        ui.add_space(8.0);
                        ui.label("Click 'Scan QR Image' or 'Add Secret' above to get started.");
                    });
                    return;
                }

                let search_lower = self.search_query.to_lowercase();
                let mut delete_target = None;
                let mut to_copy = None;

                for acc in &self.accounts {
                    if !search_lower.is_empty()
                        && !acc.issuer.to_lowercase().contains(&search_lower)
                        && !acc.account_name.to_lowercase().contains(&search_lower)
                    {
                        continue;
                    }

                    let is_copied = self
                        .copied_account_id
                        .as_ref()
                        .map(|(id, _)| id == &acc.id)
                        .unwrap_or(false);

                    let totp_res = acc.generate_current();

                    egui::Frame::group(ui.style())
                        .fill(egui::Color32::from_rgb(24, 28, 40))
                        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(38, 45, 62)))
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                // Issuer & Account info + Actions header
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&acc.issuer)
                                            .strong()
                                            .size(15.0)
                                            .color(egui::Color32::from_rgb(147, 197, 253)),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("({})", acc.account_name))
                                            .weak()
                                            .size(13.0),
                                    );

                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button("🗑").on_hover_text("Remove account").clicked() {
                                            delete_target = Some(acc.id.clone());
                                        }

                                        if let Ok((_, rem, _)) = &totp_res {
                                            let timer_color = if *rem <= 5 {
                                                egui::Color32::from_rgb(239, 68, 68)
                                            } else if *rem <= 10 {
                                                egui::Color32::from_rgb(245, 158, 11)
                                            } else {
                                                egui::Color32::from_rgb(52, 211, 153)
                                            };

                                            ui.label(
                                                egui::RichText::new(format!("⏱ {}s", rem))
                                                    .color(timer_color)
                                                    .strong()
                                                    .size(13.0),
                                            );
                                        }
                                    });
                                });

                                ui.add_space(4.0);

                                match totp_res {
                                    Ok((ref code, rem, progress)) => {
                                        let formatted = TotpAccount::format_code_display(code);
                                        let timer_color = if rem <= 5 {
                                            egui::Color32::from_rgb(239, 68, 68)
                                        } else if rem <= 10 {
                                            egui::Color32::from_rgb(245, 158, 11)
                                        } else {
                                            egui::Color32::from_rgb(52, 211, 153)
                                        };

                                        ui.horizontal(|ui| {
                                            // Clickable TOTP code
                                            let code_label = ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&formatted)
                                                        .monospace()
                                                        .size(26.0)
                                                        .strong()
                                                        .color(egui::Color32::WHITE),
                                                )
                                                .sense(egui::Sense::click()),
                                            );

                                            if code_label.clicked() {
                                                to_copy = Some((code.clone(), acc.id.clone()));
                                            }
                                            if code_label.hovered() {
                                                ui.output_mut(|o| o.cursor_icon = egui::CursorIcon::PointingHand);
                                            }

                                            ui.add_space(8.0);

                                            // Copy button with immediate inline feedback
                                            if is_copied {
                                                ui.add(
                                                    egui::Button::new(
                                                        egui::RichText::new("✓ Copied")
                                                            .size(12.0)
                                                            .strong()
                                                            .color(egui::Color32::from_rgb(52, 211, 153)),
                                                    )
                                                    .fill(egui::Color32::from_rgb(16, 50, 35)),
                                                );
                                            } else {
                                                if ui.add(
                                                    egui::Button::new(
                                                        egui::RichText::new("📋 Copy").size(12.0)
                                                    )
                                                ).clicked() {
                                                    to_copy = Some((code.clone(), acc.id.clone()));
                                                }
                                            }
                                        });

                                        ui.add_space(2.0);

                                        // Progress bar
                                        let bar = egui::ProgressBar::new(progress)
                                            .fill(timer_color)
                                            .animate(false);
                                        ui.add(bar);
                                    }
                                    Err(ref e) => {
                                        ui.label(egui::RichText::new(format!("Error: {e}")).color(egui::Color32::RED));
                                    }
                                }
                            });
                        });
                    ui.add_space(8.0);
                }

                if let Some((code, id)) = to_copy {
                    self.copy_to_clipboard(&code, &id, ctx);
                }

                if let Some(target) = delete_target {
                    self.account_to_delete = Some(target);
                }
            });
        });
    }
}

pub fn run_gui() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 560.0])
            .with_min_inner_size([380.0, 400.0])
            .with_title("TOTP Authenticator"),
        ..Default::default()
    };

    eframe::run_native(
        "TOTP Authenticator",
        native_options,
        Box::new(|cc| Ok(Box::new(TotpApp::new(cc)))),
    )
}
