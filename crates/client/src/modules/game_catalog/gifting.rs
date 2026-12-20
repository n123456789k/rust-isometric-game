use web_time::UNIX_EPOCH;
use web_time::{SystemTime};

use avatar::figure::parse_figure;

use super::gift::{BOX_IMAGE, GiftClick, GiftDialog, MESSAGE_FIELD, MESSAGE_MAX, NAME_FIELD, NAME_MAX, Sender, Target};
use super::product::alert;
use super::{Catalog, NAME};
use crate::furni_image::{FurniLook, Wrapped};
use crate::host::{AlertKind, Ctx, Focus, tab_next};
use crate::portrait::Faces;

const MODERATOR: i32 = 5;

fn random_pick() -> usize {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as usize)
}

impl Catalog {
    pub(super) fn open_gift(&mut self, ctx: &mut Ctx) {
        let (Some(boot), Some(config)) = (ctx.state.boot.clone(), self.wrapping.as_ref()) else { return };
        let Some(confirmation) = self.confirmation.take() else { return };
        let p = confirmation.purchase;
        let (name, moderator) = ctx.state.me.as_ref().map_or((String::new(), false), |m| (m.name.clone(), m.security_level >= MODERATOR));
        let target = Target { page_id: p.page_id, offer_id: p.offer_id, extra: p.extra };
        let sender = Sender { name: &name, moderator };
        let mut dialog = GiftDialog::new(&boot.content.ui.catalog, config, &boot.gamedata, sender, target, random_pick());
        dialog.window.center(ctx.state.screen.size());
        self.gift = Some(dialog);
        ctx.state.focus = Some(Focus::new(NAME, NAME_FIELD, ""));
    }

    pub(super) fn close_gift(&mut self, ctx: &mut Ctx) -> bool {
        if ctx.state.focus.as_ref().is_some_and(|f| f.is(NAME, NAME_FIELD) || f.is(NAME, MESSAGE_FIELD)) {
            ctx.state.focus = None;
        }
        self.gift.take().is_some()
    }

    pub(super) fn gift_tab(&mut self, ctx: &mut Ctx, field: &str, backward: bool) {
        let Some(dialog) = self.gift.as_ref() else { return };
        let Some(next) = tab_next(&[NAME_FIELD, MESSAGE_FIELD], field, backward) else { return };
        let text = if next == NAME_FIELD { &dialog.name } else { &dialog.message };
        ctx.state.focus = Some(Focus::tabbed(NAME, next, text.clone()));
    }

    pub(super) fn gift_click(&mut self, ctx: &mut Ctx, click: GiftClick) {
        let Some(boot) = ctx.state.boot.clone() else { return };
        let Some(dialog) = self.gift.as_mut() else { return };
        match click {
            GiftClick::Cancel => {
                self.close_gift(ctx);
            }
            GiftClick::Give => {
                if dialog.window.root.find("give_gift_button").is_some_and(|b| b.state == ui::skin::State::Disabled) {
                    return;
                }
                let gift = dialog.give();
                ctx.send("PurchaseFromCatalogAsGift", |w| gift.write(w));
            }
            GiftClick::Name => ctx.state.focus = Some(Focus::new(NAME, NAME_FIELD, dialog.name.clone())),
            GiftClick::Message => ctx.state.focus = Some(Focus::new(NAME, MESSAGE_FIELD, dialog.message.clone())),
            other => dialog.press(other, &boot.gamedata),
        }
    }

    pub(super) fn observe_gift(&mut self, ctx: &mut Ctx) {
        let Some(dialog) = self.gift.as_mut() else { return };
        let Some(boot) = ctx.state.boot.as_ref() else { return };
        let focus = ctx.state.focus.as_mut().filter(|f| f.owner == NAME);
        let field = focus.as_ref().map(|f| f.field);
        if let Some(f) = focus {
            let (target, max) = match f.field {
                NAME_FIELD => (&mut dialog.name, NAME_MAX),
                MESSAGE_FIELD => (&mut dialog.message, MESSAGE_MAX),
                _ => return dialog.set_texts(&boot.gamedata.texts, None),
            };
            if f.text.chars().count() > max {
                f.text = f.text.chars().take(max).collect();
            }
            target.clone_from(&f.text);
        }
        dialog.set_texts(&boot.gamedata.texts, field);
    }

    pub(super) fn submit_gift_name(&mut self, ctx: &mut Ctx) {
        if let Some(dialog) = self.gift.as_ref() {
            ctx.state.focus = Some(Focus::new(NAME, MESSAGE_FIELD, dialog.message.clone()));
        }
    }

    pub(super) fn gift_receiver_not_found(&mut self, ctx: &mut Ctx) {
        let Some(dialog) = self.gift.as_mut() else { return };
        dialog.enable_give(true);
        ctx.emit(alert(
            AlertKind::Alert,
            "${catalog.gift_wrapping.receiver_not_found.title}",
            "${catalog.gift_wrapping.receiver_not_found.info}",
        ));
    }

    pub(super) fn draw_gift_images(&mut self, ctx: &mut Ctx) {
        self.gift_box.clear();
        self.gift_head.clear();
        let Some(boot) = ctx.state.boot.clone() else { return };
        let Some(dialog) = self.gift.as_mut() else { return };
        if let (Some(look), Some(rect)) = (dialog.look.as_ref(), dialog.window.rect_of(BOX_IMAGE)) {
            let center = [(rect.w / 2) as f32, (rect.h / 2) as f32];
            let wrapped = Wrapped { direction: look.direction, frames: look.frames, center };
            let furni = FurniLook { class: &look.class, state: 0, color: look.color };
            self.images.wrapped(&mut ctx.state.assets, &boot.gamedata, furni, wrapped, &mut self.gift_box);
        }
        if !dialog.show_face {
            return;
        }
        let Some(me) = ctx.state.me.as_ref() else { return };
        if self.figure.0 != me.figure {
            self.figure = (me.figure.clone(), parse_figure(&me.figure));
        }
        let mut faces = Faces { avatar: &boot.content.avatar, gamedata: &boot.gamedata, assets: &mut ctx.state.assets };
        let size = faces.head(&mut self.composer, &self.figure.1, &mut self.gift_head);
        dialog.show_head(size);
    }
}
