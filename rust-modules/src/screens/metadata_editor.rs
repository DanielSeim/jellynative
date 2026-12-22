//! Editable stock administrator form. Changes stay local until the user saves them.
use crate::catalog::ServerId;
use crate::jf::{
    metadata_editor::{self as metadata, Choice, Document, Draft, Error, Field, Kind},
    music::Binding,
};
use crate::screens::registry::media_delete_dialog::{
    Dialog as DeleteDialog, MENU_DELETE_CANCEL, MENU_DELETE_CONFIRM,
};
use crate::screens::registry::{AppFx, AppLike, AppMsg, ContentPanel, ContentReq};
use crate::ui::{
    frame::Budget,
    icons::{self, Icon},
    label::{HAlign, Label},
    screen::{
        Activate, At, AxisMask, Dir, DrawFrame, EdgeRule, ElemKind, Enter, FocusTarget, Focusable,
        GroupKind, GroupSpec, Hover, Placed, RenderStrategy, Screen, ScreenEvent, Seat, Step, Stop,
    },
    text_buffer::TextBuffer,
    text_view::TextView,
    theme, widgets, Rect,
};
use nj_machine::machine::{
    Canon, Cx, Delivery, Edge, Effects, EntryId, FocusKey, Fx, GroupId, Handled, InputKind,
    InstanceId, Key, LogicalState, Machine, MachineId, TextEdit,
};
use nj_machine::present::Provenance;
use nj_platform::i18n::msg;
use serde_json::{json, Value};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) const SHAPE: &str = "MetadataEditor{sid:u32,rk:str,binding:(u32,u32),focus:u32,mode:str,doc:?(movie:bool,can_delete:bool,path:str),fields:[{field:str,value:str}],draft:[{field:str,value:str}],edit:?(str,str,u32),pending:bool,saving:bool,failed:bool,invalid:bool,scroll:f32,delete:?(binding:(u32,u32),pending:bool,failed:bool)}";
pub(crate) const NAME: &str = "metadata_editor";
const BACK: u32 = 1;
const PATH: u32 = 2;
const MORE: u32 = 3;
const MORE_DELETE: u32 = 10;
const MORE_IMAGES: u32 = 11;
const MORE_SUBTITLES: u32 = 12;
const MORE_IDENTIFY: u32 = 13;
const MORE_INFO: u32 = 14;
const MORE_REFRESH: u32 = 15;
const MORE_FRAME: Rect = Rect::new(1823.0, 20.3, 75.0, 75.0);
const FIRST: u32 = 100;
const GROUP: GroupId = GroupId(0);
const BACK_FRAME: Rect = Rect::new(21.3, 20.3, 75.0, 75.0);
const VIEW: Rect = Rect::new(0.0, 129.0, 1920.0, 951.0);
const X: f32 = 244.5;
const W: f32 = 1431.0;

#[derive(Clone, Debug)]
enum Mode {
    Main,
    More,
    DeleteConfirm,
    Choices(Field),
    List(Field),
    PersonType(usize),
    Discard,
}
#[derive(Clone, Debug)]
enum Action {
    Field(Field),
    Select(Field, String),
    Add(Field),
    ListText(Field, usize),
    PersonText(usize, &'static str),
    PersonType(usize),
    SelectPersonType(usize, String),
    Remove(Field, usize),
    Done,
    Cancel,
    Reset,
    Save,
    Discard,
}
#[derive(Clone)]
struct Row {
    action: Action,
    label: String,
    value: String,
    style: Style,
    checked: bool,
    heading: Option<&'static str>,
    help: Option<&'static str>,
}
#[derive(Clone, Copy)]
enum Style {
    Input,
    Date,
    Multiline,
    Select,
    Check,
    Button,
    Option,
}

impl Row {
    fn new(action: Action, label: &str, value: String, style: Style) -> Self {
        Self {
            action,
            label: label.to_owned(),
            value,
            style,
            checked: false,
            heading: None,
            help: None,
        }
    }
    fn button(action: Action, label: &str) -> Self {
        Self::new(action, label, String::new(), Style::Button)
    }
    fn height(&self) -> f32 {
        match self.style {
            Style::Multiline => 156.0,
            Style::Button | Style::Check | Style::Option => 70.0,
            _ => 69.4,
        }
    }
    fn pitch(&self) -> f32 {
        match self.style {
            Style::Button | Style::Check | Style::Option => 96.0,
            _ => self.height() + 88.0 + if self.help.is_some() { 45.0 } else { 0.0 },
        }
    }
}

fn label(doc: &Document, field: &Field) -> String {
    use Field::*;
    let text = match field {
        Name => msg::jellyfin_metadata_name(),
        OriginalTitle => msg::jellyfin_metadata_original_title(),
        SortName => msg::jellyfin_metadata_sort_name(),
        DateCreated => msg::jellyfin_metadata_date_created(),
        CommunityRating => msg::jellyfin_metadata_community_rating(),
        CriticRating => msg::jellyfin_metadata_critic_rating(),
        Tagline => msg::jellyfin_metadata_tagline(),
        Overview => msg::jellyfin_metadata_overview(),
        PremiereDate => msg::jellyfin_metadata_premiere_date(),
        Year => msg::jellyfin_metadata_year(),
        OfficialRating => msg::jellyfin_metadata_official_rating(),
        CustomRating => msg::jellyfin_metadata_custom_rating(),
        AspectRatio => msg::jellyfin_metadata_aspect_ratio(),
        Video3d => msg::jellyfin_metadata_video3d(),
        EpisodeNumber => msg::jellyfin_metadata_episode_number(),
        SeasonNumber => msg::jellyfin_metadata_season_number(),
        AirsBeforeSeason => msg::jellyfin_metadata_airs_before_season(),
        AirsAfterSeason => msg::jellyfin_metadata_airs_after_season(),
        AirsBeforeEpisode => msg::jellyfin_metadata_airs_before_episode(),
        Provider(name) => return doc.provider_label(name),
        Genres => msg::jellyfin_metadata_genres(),
        People => msg::jellyfin_metadata_people(),
        Studios => msg::jellyfin_metadata_studios(),
        Tags => msg::jellyfin_metadata_tags(),
        Language => msg::jellyfin_metadata_language(),
        Country => msg::jellyfin_metadata_country(),
        LockData => msg::jellyfin_metadata_lock(),
        Enabled(name) => {
            return match name.as_str() {
                "Name" => msg::jellyfin_metadata_name_field(),
                "Overview" => msg::jellyfin_metadata_overview_field(),
                "Genres" => msg::jellyfin_metadata_genres(),
                "OfficialRating" => msg::jellyfin_metadata_rating_field(),
                "Cast" => msg::jellyfin_metadata_cast(),
                "ProductionLocations" => msg::jellyfin_metadata_production_locations(),
                "Studios" => msg::jellyfin_metadata_studios(),
                "Tags" => msg::jellyfin_metadata_tags(),
                _ => name,
            }
            .trim_end_matches(':')
            .to_owned()
        }
    };
    text.to_owned()
}
fn display(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        text.to_owned()
    } else if value.is_number() {
        value.to_string()
    } else if let Some(rows) = value.as_array() {
        rows.iter()
            .filter_map(|row| row.as_str().or_else(|| row.get("Name")?.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    }
}
fn person_choices() -> Vec<Choice> {
    [
        ("Actor", msg::jellyfin_metadata_actor()),
        ("Director", msg::jellyfin_metadata_director()),
        ("Composer", msg::jellyfin_metadata_composer()),
        ("Writer", msg::jellyfin_metadata_writer()),
        ("GuestStar", msg::jellyfin_metadata_guest_star()),
        ("Producer", msg::jellyfin_metadata_producer()),
        ("Conductor", msg::jellyfin_metadata_conductor()),
        ("Lyricist", msg::jellyfin_metadata_lyricist()),
        ("Arranger", msg::jellyfin_metadata_person_arranger()),
        ("Engineer", msg::jellyfin_metadata_person_engineer()),
        ("Mixer", msg::jellyfin_metadata_person_mixer()),
        ("Remixer", msg::jellyfin_metadata_person_remixer()),
        ("Creator", msg::jellyfin_metadata_person_creator()),
        ("Artist", msg::jellyfin_metadata_person_artist()),
        ("AlbumArtist", msg::jellyfin_metadata_person_album_artist()),
        ("Author", msg::jellyfin_metadata_person_author()),
        ("Illustrator", msg::jellyfin_metadata_person_illustrator()),
        ("Penciller", msg::jellyfin_metadata_person_penciller()),
        ("Inker", msg::jellyfin_metadata_person_inker()),
        ("Colorist", msg::jellyfin_metadata_person_colorist()),
        ("Letterer", msg::jellyfin_metadata_person_letterer()),
        ("CoverArtist", msg::jellyfin_metadata_person_cover_artist()),
        ("Editor", msg::jellyfin_metadata_person_editor()),
        ("Translator", msg::jellyfin_metadata_person_translator()),
    ]
    .into_iter()
    .map(|(value, label)| Choice {
        value: value.into(),
        label: label.into(),
    })
    .collect()
}

pub(crate) struct MetadataEditor {
    entry: EntryId,
    instance: InstanceId,
    sid: ServerId,
    rk: String,
    binding: Binding,
    selected: u32,
    mode: Mode,
    doc: Option<Document>,
    draft: Draft,
    edit: Option<(Action, TextBuffer)>,
    receipt: Option<Receiver<Result<Document, Error>>>,
    saving: bool,
    failed: bool,
    invalid: bool,
    scroll: f32,
    rows: Vec<Row>,
    offsets: Vec<f32>,
    deletion: Option<DeleteDialog>,
}
impl MetadataEditor {
    pub(crate) fn new(
        entry: EntryId,
        instance: InstanceId,
        sid: ServerId,
        rk: String,
        binding: Binding,
    ) -> Self {
        Self {
            entry,
            instance,
            sid,
            rk,
            binding,
            selected: BACK,
            mode: Mode::Main,
            doc: None,
            draft: Draft::new(),
            edit: None,
            receipt: None,
            saving: false,
            failed: false,
            invalid: false,
            scroll: 0.0,
            rows: Vec::new(),
            offsets: Vec::new(),
            deletion: None,
        }
    }
    fn key(&self, elem: u32) -> FocusKey<u32> {
        FocusKey {
            entry: self.entry,
            elem,
        }
    }
    fn value(&self, field: &Field) -> Value {
        self.draft
            .get(field)
            .cloned()
            .or_else(|| self.doc.as_ref().map(|doc| doc.value(field)))
            .unwrap_or(Value::Null)
    }
    fn stage(&mut self, field: Field, value: Value) {
        if self
            .doc
            .as_ref()
            .is_some_and(|doc| doc.value(&field) == value)
        {
            self.draft.remove(&field);
        } else {
            self.draft.insert(field, value);
        }
        self.invalid = false;
        self.rebuild_rows();
    }
    fn list(&self, field: &Field) -> Vec<Value> {
        self.value(field).as_array().cloned().unwrap_or_default()
    }
    fn build_rows(&self) -> Vec<Row> {
        let Some(doc) = self
            .doc
            .as_ref()
            .filter(|_| !self.failed && self.receipt.is_none())
        else {
            return vec![];
        };
        match &self.mode {
            Mode::Main => {
                let mut rows = Vec::new();
                for field in doc.fields() {
                    let value = self.value(&field);
                    let mut text = display(&value);
                    let style = match doc.kind(&field) {
                        Kind::Options(options) => {
                            if let Some(choice) = options
                                .iter()
                                .find(|c| Some(c.value.as_str()) == value.as_str())
                            {
                                text = choice.label.clone();
                            }
                            Style::Select
                        }
                        Kind::Strings | Kind::People => Style::Select,
                        Kind::Toggle => Style::Check,
                        Kind::Multiline => Style::Multiline,
                        Kind::Date => {
                            text = crate::ui::fmt::pretty_date(&text, 0);
                            Style::Date
                        }
                        _ => Style::Input,
                    };
                    let mut row = Row::new(
                        Action::Field(field.clone()),
                        &label(doc, &field),
                        text,
                        style,
                    );
                    row.checked = value.as_bool().unwrap_or(false);
                    if field == Field::DateCreated {
                        row.help = Some(msg::jellyfin_metadata_date_added_help());
                    }
                    row.heading = match &field {
                        Field::Provider(_)
                            if !rows.iter().any(|row: &Row| {
                                matches!(&row.action, Action::Field(Field::Provider(_)))
                            }) =>
                        {
                            Some(msg::jellyfin_metadata_external_ids())
                        }
                        Field::Language => Some(msg::jellyfin_metadata_settings()),
                        Field::Enabled(name) if name == "Name" => {
                            Some(msg::jellyfin_metadata_enabled())
                        }
                        _ => None,
                    };
                    rows.push(row);
                }
                rows.extend([
                    Row::button(Action::Cancel, msg::jellyfin_metadata_cancel()),
                    Row::button(Action::Reset, msg::jellyfin_metadata_reset()),
                    Row::button(Action::Save, msg::jellyfin_metadata_save()),
                ]);
                rows
            }
            Mode::Choices(field) => {
                let Kind::Options(options) = doc.kind(field) else {
                    return vec![];
                };
                let selected = self.value(field);
                options
                    .into_iter()
                    .map(|choice| {
                        let mut row = Row::new(
                            Action::Select(field.clone(), choice.value.clone()),
                            &choice.label,
                            String::new(),
                            Style::Option,
                        );
                        row.checked = selected.as_str() == Some(choice.value.as_str());
                        row
                    })
                    .collect()
            }
            Mode::List(field) => {
                let mut rows = vec![Row::button(
                    Action::Add(field.clone()),
                    msg::jellyfin_metadata_add(),
                )];
                for (i, item) in self.list(field).iter().enumerate() {
                    if *field == Field::People {
                        for (part, title, style) in [
                            ("Name", msg::jellyfin_metadata_person_name(), Style::Input),
                            ("Type", msg::jellyfin_metadata_person_type(), Style::Select),
                            ("Role", msg::jellyfin_metadata_person_role(), Style::Input),
                        ] {
                            let action = if part == "Type" {
                                Action::PersonType(i)
                            } else {
                                Action::PersonText(i, part)
                            };
                            let mut value = display(item.get(part).unwrap_or(&Value::Null));
                            if part == "Type" {
                                if let Some(choice) =
                                    person_choices().into_iter().find(|c| c.value == value)
                                {
                                    value = choice.label;
                                }
                            }
                            rows.push(Row::new(action, title, value, style));
                        }
                    } else {
                        rows.push(Row::new(
                            Action::ListText(field.clone(), i),
                            &label(doc, field),
                            display(item),
                            Style::Input,
                        ));
                    }
                    rows.push(Row::button(
                        Action::Remove(field.clone(), i),
                        msg::jellyfin_metadata_remove(),
                    ));
                }
                rows.push(Row::button(Action::Done, msg::jellyfin_metadata_save()));
                rows
            }
            Mode::PersonType(index) => {
                let people = self.list(&Field::People);
                let current = people
                    .get(*index)
                    .and_then(|v| v.get("Type"))
                    .and_then(Value::as_str);
                person_choices()
                    .into_iter()
                    .map(|choice| {
                        let mut row = Row::new(
                            Action::SelectPersonType(*index, choice.value.clone()),
                            &choice.label,
                            String::new(),
                            Style::Option,
                        );
                        row.checked = current == Some(choice.value.as_str());
                        row
                    })
                    .collect()
            }
            Mode::More | Mode::DeleteConfirm => vec![],
            Mode::Discard => vec![
                Row::button(Action::Done, msg::jellyfin_metadata_cancel()),
                Row::button(Action::Discard, msg::jellyfin_metadata_discard_confirm()),
            ],
        }
    }
    fn rebuild_rows(&mut self) {
        self.rows = self.build_rows();
        let mut y = if matches!(self.mode, Mode::Discard) {
            310.0
        } else if matches!(self.mode, Mode::Main) {
            397.0
        } else {
            230.0
        };
        self.offsets = self
            .rows
            .iter()
            .map(|row| {
                if row.heading.is_some() {
                    y += 86.0;
                }
                let at = y;
                y += row.pitch();
                at
            })
            .collect();
    }
    fn menu_keys(&self) -> Vec<u32> {
        let Some(doc) = self.doc.as_ref() else {
            return vec![];
        };
        [
            doc.can_delete().then_some(MORE_DELETE),
            Some(MORE_IMAGES),
            Some(MORE_SUBTITLES),
            doc.is_movie().then_some(MORE_IDENTIFY),
            Some(MORE_INFO),
            Some(MORE_REFRESH),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
    fn keys(&self) -> Vec<u32> {
        if matches!(self.mode, Mode::DeleteConfirm) {
            return vec![MENU_DELETE_CANCEL, MENU_DELETE_CONFIRM];
        }
        if matches!(self.mode, Mode::More) {
            let mut keys = vec![BACK];
            keys.extend(self.menu_keys());
            return keys;
        }
        let mut keys = vec![BACK];
        if matches!(self.mode, Mode::Main) && !self.rows.is_empty() {
            keys.extend([MORE, PATH]);
        }
        keys.extend(FIRST..FIRST + self.rows.len() as u32);
        keys
    }
    fn frame(&self, elem: u32) -> Option<Rect> {
        if matches!(self.mode, Mode::DeleteConfirm) {
            return [MENU_DELETE_CANCEL, MENU_DELETE_CONFIRM]
                .contains(&elem)
                .then(|| DeleteDialog::rect(elem, false));
        }
        if elem == BACK {
            return Some(BACK_FRAME);
        }
        if matches!(self.mode, Mode::More) {
            let keys = self.menu_keys();
            let index = keys.iter().position(|key| *key == elem)?;
            let gap = if keys.first() == Some(&MORE_DELETE) {
                15.375
            } else {
                0.0
            };
            let y = (1080.0 - (keys.len() as f32 * 76.906 + gap)) / 2.0
                + index as f32 * 76.906
                + if index > 0 { gap } else { 0.0 };
            return Some(Rect::new(778.75, y, 362.5, 76.906));
        }
        if elem == MORE && matches!(self.mode, Mode::Main) && !self.rows.is_empty() {
            return Some(MORE_FRAME);
        }
        if elem == PATH && matches!(self.mode, Mode::Main) && !self.rows.is_empty() {
            return Some(Rect::new(X, 239.8 - self.scroll, W, 69.4));
        }
        let index = elem.checked_sub(FIRST)? as usize;
        let row = self.rows.get(index)?;
        let y = self.offsets.get(index)? - self.scroll;
        Some(Rect::new(X, y, W, row.height()))
    }
    fn scroll_to(&mut self, elem: u32) {
        if matches!(self.mode, Mode::More | Mode::DeleteConfirm) {
            return;
        }
        if elem == BACK || elem == MORE {
            self.scroll = 0.0;
            return;
        }
        if let Some(frame) = self.frame(elem) {
            if frame.y < VIEW.y + 85.0 {
                self.scroll = (self.scroll + frame.y - VIEW.y - 85.0).max(0.0);
            } else if frame.y + frame.h > VIEW.y + VIEW.h - 80.0 {
                self.scroll += frame.y + frame.h - (VIEW.y + VIEW.h - 80.0);
            }
        }
    }
    fn focus<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        self.selected = elem;
        self.scroll_to(elem);
        fx.push(Fx::Deliver(
            MachineId::Instance(self.instance),
            Delivery::Screen(ScreenEvent::Enter(Enter::Fresh {
                focus: FocusTarget::Elem(self.key(elem)),
            })),
        ));
        fx.invalidate(Provenance::Input);
    }
    fn change_mode<H: AppLike>(&mut self, mode: Mode, elem: u32, fx: &mut Effects<'_, H>) {
        self.mode = mode;
        self.scroll = 0.0;
        self.rebuild_rows();
        self.focus(elem, fx);
    }
    fn field_key(&self, field: &Field) -> u32 {
        self.doc
            .as_ref()
            .and_then(|doc| doc.fields().iter().position(|f| f == field))
            .map_or(FIRST, |i| FIRST + i as u32)
    }
    fn back<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if self.saving {
            return;
        }
        match self.mode.clone() {
            Mode::More => self.change_mode(Mode::Main, MORE, fx),
            Mode::DeleteConfirm => {
                if self.deletion.as_ref().is_some_and(DeleteDialog::pending) {
                    return;
                }
                self.deletion = None;
                self.change_mode(Mode::More, MORE_DELETE, fx);
            }
            Mode::Choices(field) | Mode::List(field) => {
                self.change_mode(Mode::Main, self.field_key(&field), fx)
            }
            Mode::PersonType(index) => {
                self.change_mode(Mode::List(Field::People), FIRST + 2 + index as u32 * 4, fx)
            }
            Mode::Discard => self.change_mode(Mode::Main, FIRST, fx),
            Mode::Main if !self.draft.is_empty() && !self.failed => {
                self.change_mode(Mode::Discard, FIRST, fx)
            }
            _ => fx.push(Fx::App(AppFx::Content(ContentReq::Back))),
        }
    }
    fn begin_text<H: AppLike>(&mut self, action: Action, text: String, fx: &mut Effects<'_, H>) {
        let caret = text.len();
        self.edit = Some((action, TextBuffer::new(text, caret)));
        self.invalid = false;
        fx.push(Fx::Deliver(
            MachineId::Instance(self.instance),
            Delivery::Keyboard { up: true },
        ));
        fx.invalidate(Provenance::Input);
    }
    fn finish_text<H: AppLike>(&mut self, fx: &mut Effects<'_, H>, notify: bool) {
        let Some((action, text)) = self.edit.take() else {
            return;
        };
        let text = text.into_text();
        let valid_nonempty = !text.trim().is_empty() && text.len() <= 16384 && !text.contains('\0');
        match action {
            Action::Field(field) => {
                if let Some(value) = self
                    .doc
                    .as_ref()
                    .and_then(|doc| metadata::parse_text(doc, &field, &text))
                {
                    self.stage(field, value);
                } else {
                    self.invalid = true;
                }
            }
            Action::Add(field) if valid_nonempty => {
                let mut rows = self.list(&field);
                if rows.len() < 500 {
                    rows.push(if field == Field::People {
                        json!({"Name":text,"Role":"","Type":"Actor"})
                    } else {
                        json!(text)
                    });
                    self.stage(field, json!(rows));
                } else {
                    self.invalid = true;
                }
            }
            Action::ListText(field, index) if valid_nonempty => {
                let mut rows = self.list(&field);
                if let Some(row) = rows.get_mut(index) {
                    *row = json!(text);
                    self.stage(field, json!(rows));
                }
            }
            Action::PersonText(index, part)
                if valid_nonempty || (part == "Role" && text.is_empty()) =>
            {
                let mut people = self.list(&Field::People);
                if let Some(person) = people.get_mut(index) {
                    person[part] = json!(text);
                    self.stage(Field::People, json!(people));
                }
            }
            _ => self.invalid = true,
        }
        if notify {
            fx.push(Fx::Deliver(
                MachineId::Instance(self.instance),
                Delivery::Keyboard { up: false },
            ));
        }
        fx.invalidate(Provenance::Input);
    }
    fn load<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        self.doc = None;
        self.draft.clear();
        self.failed = false;
        self.invalid = false;
        self.saving = false;
        self.mode = Mode::Main;
        self.scroll = 0.0;
        self.rebuild_rows();
        let (reply, receipt) = mpsc::channel();
        self.receipt = Some(receipt);
        fx.push(Fx::App(AppFx::MediaMetadataRead {
            sid: self.sid,
            binding: self.binding,
            key: self.rk.clone(),
            reply,
        }));
        self.focus(BACK, fx);
    }
    fn menu_activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if !self.menu_keys().contains(&elem) {
            return;
        }
        let panel = match elem {
            MORE_DELETE => {
                self.deletion = Some(DeleteDialog::new(self.binding));
                self.change_mode(Mode::DeleteConfirm, MENU_DELETE_CANCEL, fx);
                return;
            }
            MORE_IMAGES => ContentPanel::ImageEditor {
                binding: self.binding,
            },
            MORE_SUBTITLES => ContentPanel::SubtitleEditor {
                binding: self.binding,
            },
            MORE_IDENTIFY => ContentPanel::Identify {
                binding: self.binding,
            },
            MORE_INFO => ContentPanel::Tracks { page: 1 },
            MORE_REFRESH => ContentPanel::MetadataRefresh {
                binding: self.binding,
            },
            _ => return,
        };
        self.change_mode(Mode::Main, MORE, fx);
        fx.push(Fx::App(AppFx::Content(ContentReq::Panel(panel))));
    }
    fn activate<H: AppLike>(&mut self, elem: u32, fx: &mut Effects<'_, H>) {
        if self.edit.is_some() {
            self.finish_text(fx, true);
            return;
        }
        if matches!(self.mode, Mode::DeleteConfirm) {
            if elem == MENU_DELETE_CANCEL {
                self.back(fx);
            } else if elem == MENU_DELETE_CONFIRM {
                if let Some(dialog) = self.deletion.as_mut() {
                    dialog.submit(self.sid, self.rk.clone(), fx);
                }
            }
            return;
        }
        if matches!(self.mode, Mode::More) && elem != BACK {
            self.menu_activate(elem, fx);
            return;
        }
        if elem == MORE && matches!(self.mode, Mode::Main) && self.keys().contains(&MORE) {
            let first = self.menu_keys().first().copied().unwrap_or(BACK);
            self.change_mode(Mode::More, first, fx);
            return;
        }
        if elem == BACK {
            self.back(fx);
            return;
        }
        if elem == PATH {
            return;
        }
        let Some(row) = elem
            .checked_sub(FIRST)
            .and_then(|i| self.rows.get(i as usize))
            .cloned()
        else {
            return;
        };
        match row.action {
            Action::Field(field) => {
                let Some(doc) = self.doc.as_ref() else { return };
                match doc.kind(&field) {
                    Kind::Options(options) => {
                        let current = self.value(&field);
                        let index = options
                            .iter()
                            .position(|c| current.as_str() == Some(c.value.as_str()))
                            .unwrap_or(0);
                        self.change_mode(Mode::Choices(field), FIRST + index as u32, fx);
                    }
                    Kind::Strings | Kind::People => self.change_mode(Mode::List(field), FIRST, fx),
                    Kind::Toggle => self.stage(field, json!(!row.checked)),
                    _ => {
                        let text = display(&self.value(&field));
                        self.begin_text(Action::Field(field), text, fx);
                    }
                }
            }
            Action::Select(field, value) => {
                self.stage(field.clone(), json!(value));
                self.change_mode(Mode::Main, self.field_key(&field), fx);
            }
            Action::Add(field) => self.begin_text(Action::Add(field), String::new(), fx),
            Action::ListText(field, i) => {
                self.begin_text(Action::ListText(field, i), row.value, fx)
            }
            Action::PersonText(i, part) => {
                self.begin_text(Action::PersonText(i, part), row.value, fx)
            }
            Action::PersonType(i) => self.change_mode(Mode::PersonType(i), FIRST, fx),
            Action::SelectPersonType(i, kind) => {
                let mut people = self.list(&Field::People);
                if let Some(person) = people.get_mut(i) {
                    person["Type"] = json!(kind);
                    self.stage(Field::People, json!(people));
                }
                self.change_mode(Mode::List(Field::People), FIRST + 2 + i as u32 * 4, fx);
            }
            Action::Remove(field, i) => {
                let mut rows = self.list(&field);
                if i < rows.len() {
                    rows.remove(i);
                    self.stage(field, json!(rows));
                }
                self.focus(elem.min(*self.keys().last().unwrap_or(&BACK)), fx);
            }
            Action::Done | Action::Cancel => self.back(fx),
            Action::Discard => fx.push(Fx::App(AppFx::Content(ContentReq::Back))),
            Action::Reset => {
                if let Some(doc) = self.doc.as_ref() {
                    let reset = doc
                        .fields()
                        .into_iter()
                        .filter(|field| *field != Field::DateCreated)
                        .map(|field| {
                            let value = match doc.kind(&field) {
                                Kind::Toggle => json!(matches!(field, Field::Enabled(_))),
                                Kind::Strings | Kind::People => json!([]),
                                Kind::Integer | Kind::Decimal => Value::Null,
                                _ => json!(""),
                            };
                            (field, value)
                        })
                        .collect::<Vec<_>>();
                    self.draft.clear();
                    self.draft.extend(
                        reset
                            .into_iter()
                            .filter(|(field, value)| doc.value(field) != *value),
                    );
                    self.rebuild_rows();
                }
                self.invalid = false;
                self.focus(FIRST, fx);
            }
            Action::Save => {
                if self.draft.is_empty() {
                    self.back(fx);
                    return;
                }
                let Some(document) = self.doc.clone() else {
                    return;
                };
                if let Some((field, _)) = self
                    .draft
                    .iter()
                    .find(|(field, value)| !metadata::valid(&document, field, value))
                {
                    let elem = self.field_key(field);
                    self.invalid = true;
                    self.focus(elem, fx);
                    return;
                }
                let (reply, receipt) = mpsc::channel();
                self.receipt = Some(receipt);
                self.saving = true;
                self.rebuild_rows();
                fx.push(Fx::App(AppFx::MediaMetadataSave {
                    document,
                    draft: self.draft.clone(),
                    reply,
                }));
                self.focus(BACK, fx);
            }
        }
        fx.invalidate(Provenance::Input);
    }
    fn tick<H: AppLike>(&mut self, fx: &mut Effects<'_, H>) {
        if let Some(dialog) = self.deletion.as_mut() {
            if dialog.poll(fx) == Some(crate::jf::media_delete::Outcome::Removed) {
                fx.push(Fx::App(AppFx::Content(ContentReq::MediaDeleted {
                    sid: self.sid,
                    key: self.rk.clone(),
                    binding: self.binding,
                })));
            }
        }
        let Some(receipt) = &self.receipt else { return };
        let result = match receipt.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(Error::Unavailable),
            Err(TryRecvError::Empty) => return,
        };
        self.receipt = None;
        let saving = std::mem::take(&mut self.saving);
        match result {
            Ok(doc) => {
                self.doc = Some(doc);
                self.draft.clear();
                self.rebuild_rows();
                if saving {
                    fx.push(Fx::App(AppFx::Content(ContentReq::MediaMetadataEdited {
                        sid: self.sid,
                        key: self.rk.clone(),
                        binding: self.binding,
                    })));
                } else {
                    self.focus(PATH, fx);
                }
            }
            Err(Error::Invalid) if saving => {
                self.invalid = true;
                self.rebuild_rows();
                self.focus(FIRST, fx);
            }
            Err(_) => {
                self.failed = true;
                self.rebuild_rows();
                self.focus(BACK, fx);
            }
        }
        self.rebuild_rows();
        fx.invalidate(Provenance::Input);
    }
}

impl<H: AppLike> Machine<H> for MetadataEditor {
    type Ev = ScreenEvent<H>;
    fn step(&mut self, event: &Self::Ev, _: &Cx<'_, H>, fx: &mut Effects<'_, H>) -> Handled {
        match event {
            ScreenEvent::Mount => self.load(fx),
            ScreenEvent::App(AppMsg::AdminMediaUpdated { sid, key, binding })
                if *sid == self.sid && key == &self.rk && *binding == self.binding =>
            {
                self.load(fx)
            }
            ScreenEvent::WillLeave(_) | ScreenEvent::Unmount | ScreenEvent::Cover => {
                if self.edit.take().is_some() {
                    fx.push(Fx::Deliver(
                        MachineId::Instance(self.instance),
                        Delivery::Keyboard { up: false },
                    ));
                }
            }
            ScreenEvent::FocusMoved { to, .. } => {
                self.selected = to.elem;
                self.scroll_to(to.elem);
                fx.invalidate(Provenance::Input);
            }
            ScreenEvent::Activate(elem) => self.activate(*elem, fx),
            ScreenEvent::Tick(_) => self.tick(fx),
            ScreenEvent::Input(input) => match &input.kind {
                InputKind::SystemKeyboard(false) => self.finish_text(fx, false),
                InputKind::Wheel { dy } if self.edit.is_none() => {
                    let end = self
                        .offsets
                        .last()
                        .zip(self.rows.last())
                        .map_or(0.0, |(y, row)| {
                            (y + row.height() - (VIEW.y + VIEW.h - 80.0)).max(0.0)
                        });
                    self.scroll = (self.scroll - *dy * 108.0).clamp(0.0, end);
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Text(edit) if self.edit.is_some() => {
                    if let Some((_, buffer)) = &mut self.edit {
                        buffer.edit(edit);
                    }
                    fx.invalidate(Provenance::Input);
                }
                InputKind::Key { key, edge, sym, .. } if *edge != Edge::Up => {
                    if let Some((_, buffer)) = &mut self.edit {
                        if *sym == crate::ui::consts::SDLK_BACKSPACE {
                            buffer.edit(&TextEdit::Backspace);
                        } else if *sym == crate::ui::consts::SDLK_CLEAR {
                            buffer.edit(&TextEdit::Clear);
                        } else {
                            match key {
                                Key::Back | Key::Ok => self.finish_text(fx, true),
                                Key::Left => buffer.edit(&TextEdit::Left),
                                Key::Right => buffer.edit(&TextEdit::Right),
                                Key::Up | Key::Down => {
                                    self.finish_text(fx, true);
                                    return Handled::No;
                                }
                                _ => return Handled::No,
                            }
                        }
                        fx.invalidate(Provenance::Input);
                    } else if *key == Key::Back {
                        self.back(fx);
                    } else {
                        return Handled::No;
                    }
                }
                _ => return Handled::No,
            },
            _ => return Handled::No,
        }
        Handled::Yes
    }
}
impl<H: AppLike> Focusable<H> for MetadataEditor {
    fn groups(&self, _: &Cx<'_, H>, out: &mut Vec<GroupSpec>) {
        out.push(GroupSpec {
            id: GROUP,
            kind: if matches!(self.mode, Mode::DeleteConfirm) {
                GroupKind::Row { wrap: false }
            } else {
                GroupKind::Column
            },
            len: self.keys().len(),
            extent: Rect::FULL,
            seat: Seat::Remembered,
            reachable: AxisMask::BOTH,
            edge: [EdgeRule::Stop; 4],
            elem: ElemKind::Bare,
        });
    }
    fn group_of(&self, elem: &u32, _: &Cx<'_, H>) -> Option<GroupId> {
        self.keys().contains(elem).then_some(GROUP)
    }
    fn neighbour(&self, key: FocusKey<u32>, dir: Dir, _: &Cx<'_, H>) -> Step<u32> {
        let keys = self.keys();
        if matches!(self.mode, Mode::Main) {
            if key.elem == BACK && dir == Dir::Right && keys.contains(&MORE) {
                return Step::Move(self.key(MORE));
            }
            if key.elem == MORE && dir == Dir::Left {
                return Step::Move(self.key(BACK));
            }
        }
        let next = keys
            .iter()
            .position(|&elem| elem == key.elem)
            .and_then(|i| match dir {
                Dir::Up | Dir::Left if matches!(self.mode, Mode::DeleteConfirm) => {
                    i.checked_sub(1).map(|p| keys[p])
                }
                Dir::Down | Dir::Right if matches!(self.mode, Mode::DeleteConfirm) => {
                    keys.get(i + 1).copied()
                }
                Dir::Up => i.checked_sub(1).map(|p| keys[p]),
                Dir::Down => keys.get(i + 1).copied(),
                _ => None,
            });
        next.map_or(Step::Edge, |elem| Step::Move(self.key(elem)))
    }
    fn place(&self, elem: &u32, _: &Cx<'_, H>, _: At) -> Option<Placed> {
        let rect = self.frame(*elem)?;
        Some(Placed {
            rect,
            rest_rect: rect,
            clip: if *elem == BACK
                || *elem == MORE
                || matches!(self.mode, Mode::More | Mode::DeleteConfirm)
            {
                Rect::FULL
            } else {
                VIEW
            },
            index: self.keys().iter().position(|e| e == elem).map(|i| i as u32),
        })
    }
    fn reconcile(&self, want: FocusKey<u32>, _: &Cx<'_, H>) -> FocusKey<u32> {
        if self.keys().contains(&want.elem) {
            want
        } else {
            self.key(BACK)
        }
    }
    fn seat(&self, _: GroupId, _: Placed, _: &Cx<'_, H>) -> FocusKey<u32> {
        self.key(if self.keys().contains(&self.selected) {
            self.selected
        } else {
            BACK
        })
    }
}
impl<H: AppLike> Screen<H> for MetadataEditor {
    fn name(&self) -> &'static str {
        NAME
    }
    fn state(&self) -> &dyn LogicalState {
        self
    }
    fn crumb(&self, _: &Cx<'_, H>) -> Option<std::borrow::Cow<'_, str>> {
        None
    }
    fn prepare(&mut self, _: &mut Budget, _: &Cx<'_, H>) {}
    fn render(&self) -> RenderStrategy {
        RenderStrategy::Page
    }
    fn strip_reachable(&self) -> bool {
        false
    }
    fn draw(&mut self, f: &mut DrawFrame<'_, '_, H>) {
        let p = f.painter.alpha(f.page_alpha);
        let selected = f
            .focus
            .current
            .filter(|focus| focus.entry == self.entry)
            .map(|key| key.elem);
        if matches!(self.mode, Mode::DeleteConfirm) {
            if let Some(dialog) = &self.deletion {
                dialog.draw(p, f.measure, selected);
            }
            for elem in self.keys() {
                if let Some(rect) = self.frame(elem) {
                    f.stop(
                        p,
                        Stop {
                            key: self.key(elem),
                            rect,
                            rest_rect: rect,
                            clip: Rect::FULL,
                            hover: Hover::Focus,
                            activate: Activate::Direct,
                        },
                    );
                }
            }
            return;
        }
        if matches!(self.mode, Mode::More) {
            theme::draw_stock_page(p);
            icons::draw(
                p,
                Icon::BackArrow,
                BACK_FRAME.inset(18.0),
                if selected == Some(BACK) {
                    theme::stock_accent()
                } else {
                    theme::stock_text()
                },
            );
            for elem in self.menu_keys() {
                if let Some(rect) = self.frame(elem) {
                    let focused = selected == Some(elem);
                    if focused {
                        p.rrect(rect, 5.0, 5.0, theme::stock_accent());
                    }
                    let (icon, label) = match elem {
                        MORE_DELETE => (
                            Icon::Delete,
                            if self.doc.as_ref().is_some_and(Document::is_movie) {
                                msg::jellyfin_media_delete_media()
                            } else {
                                msg::jellyfin_media_delete_episode()
                            },
                        ),
                        MORE_IMAGES => (Icon::LibraryPhoto, msg::jellyfin_artwork_action()),
                        MORE_SUBTITLES => (
                            Icon::StockClosedCaption,
                            msg::jellyfin_subtitles_editor_action(),
                        ),
                        MORE_IDENTIFY => (Icon::Edit, msg::jellyfin_identify_title()),
                        MORE_INFO => (Icon::InfoFilled, msg::jellyfin_detail_media_info()),
                        _ => (Icon::StockRefresh, msg::jellyfin_media_refresh_title()),
                    };
                    let ink = if focused {
                        theme::TINT_WHITE
                    } else {
                        theme::stock_text()
                    };
                    icons::draw(
                        p,
                        icon,
                        Rect::new(rect.x + 33.0, rect.cy() - 15.0, 30.0, 30.0),
                        ink,
                    );
                    let text = f.measure.fit_line(label, rect.w - 118.0, 27, false);
                    Label::new(text.as_ptr(), 27, ink).draw(
                        p,
                        Rect::new(rect.x + 114.0, rect.y + 23.0, rect.w - 118.0, 45.0),
                    );
                }
            }
            for elem in self.keys() {
                if let Some(rect) = self.frame(elem) {
                    f.stop(
                        p,
                        Stop {
                            key: self.key(elem),
                            rect,
                            rest_rect: rect,
                            clip: Rect::FULL,
                            hover: Hover::Focus,
                            activate: Activate::Direct,
                        },
                    );
                }
            }
            return;
        }
        theme::draw_stock_page(p);
        theme::draw_stock_header(p, Rect::new(0.0, 0.0, 1920.0, 129.0));
        icons::draw(
            p,
            Icon::BackArrow,
            BACK_FRAME.inset(18.0),
            if selected == Some(BACK) {
                theme::stock_accent()
            } else {
                theme::stock_header_ink()
            },
        );
        if self.keys().contains(&MORE) {
            icons::draw(
                p,
                Icon::MoreVertical,
                MORE_FRAME.inset(22.5),
                if selected == Some(MORE) {
                    theme::stock_accent()
                } else {
                    theme::stock_header_ink()
                },
            );
        }
        let title = self
            .doc
            .as_ref()
            .and_then(|doc| match &self.mode {
                Mode::List(field) | Mode::Choices(field) => Some(label(doc, field)),
                Mode::PersonType(_) => Some(msg::jellyfin_metadata_person_type().to_owned()),
                _ => None,
            })
            .unwrap_or_else(|| msg::jellyfin_metadata_title().into());
        TextView::new(&title, theme::size::HEADLINE, theme::stock_header_ink())
            .with_measure(f.measure)
            .max_lines(1)
            .draw(p, Rect::new(112.0, 53.0, 1400.0, 43.0));
        if self.receipt.is_some() || self.failed || matches!(self.mode, Mode::Discard) {
            let text = if self.failed {
                msg::jellyfin_metadata_error()
            } else if matches!(self.mode, Mode::Discard) {
                msg::jellyfin_metadata_discard()
            } else {
                msg::jellyfin_metadata_loading()
            };
            let y = if matches!(self.mode, Mode::Discard) {
                140.0
            } else {
                450.0
            };
            TextView::new(text, theme::size::LABEL, theme::stock_text())
                .with_measure(f.measure)
                .h(HAlign::Center)
                .draw(p, Rect::new(X, y, W, 100.0));
        }
        let body = p.clipped(VIEW);
        if matches!(self.mode, Mode::Main) {
            if let Some(doc) = self
                .doc
                .as_ref()
                .filter(|_| !self.failed && self.receipt.is_none())
            {
                TextView::new(
                    msg::jellyfin_metadata_path(),
                    theme::size::LABEL,
                    theme::stock_text(),
                )
                .with_measure(f.measure)
                .max_lines(1)
                .draw(body, Rect::new(X, 192.8 - self.scroll, W, 44.0));
                let path_frame = Rect::new(X, 239.8 - self.scroll, W, 69.4);
                body.rrect(path_frame, 5.0, 5.0, theme::stock_field());
                if selected == Some(PATH) {
                    body.rring(path_frame, 5.0, 2.0, theme::stock_select_focus());
                }
                TextView::new(&doc.path(), theme::size::LABEL, theme::stock_text())
                    .with_measure(f.measure)
                    .max_lines(1)
                    .draw(
                        body,
                        Rect::new(X + 11.0, 257.0 - self.scroll, W - 22.0, 55.0),
                    );
            }
        }
        for (i, row) in self.rows.iter().enumerate() {
            let elem = FIRST + i as u32;
            let Some(frame) = self.frame(elem) else {
                continue;
            };
            if frame.y + frame.h < VIEW.y || frame.y > VIEW.y + VIEW.h + 50.0 {
                continue;
            }
            let focused = selected == Some(elem);
            if let Some(heading) = row.heading {
                TextView::new(heading, theme::size::DISPLAY, theme::stock_text())
                    .with_measure(f.measure)
                    .max_lines(1)
                    .draw(body, Rect::new(X, frame.y - 115.0, W, 64.0));
            }
            if focused && matches!(&row.action, Action::Add(_)) {
                if let Some((_, buffer)) = self.edit.as_ref() {
                    let mut text = buffer.text().to_owned();
                    text.insert(buffer.caret(), '|');
                    body.rrect(frame, 5.0, 5.0, theme::stock_field());
                    body.rring(frame, 5.0, 2.0, theme::stock_select_focus());
                    TextView::new(&text, theme::size::HEADLINE, theme::stock_text())
                        .with_measure(f.measure)
                        .max_lines(1)
                        .draw(body, frame.inset(17.0));
                    continue;
                }
            }
            match row.style {
                Style::Select => widgets::draw_tv_form_select(
                    body, f.measure, frame, &row.label, &row.value, focused,
                ),
                Style::Check => widgets::draw_tv_form_checkbox(
                    body,
                    f.measure,
                    frame,
                    &row.label,
                    focused,
                    row.checked,
                ),
                Style::Option => widgets::draw_tv_view_option(
                    body,
                    f.measure,
                    frame,
                    &row.label,
                    focused,
                    row.checked,
                ),
                Style::Button => {
                    let paint = if focused { frame.scaled(1.025) } else { frame };
                    body.rrect(
                        paint,
                        5.0,
                        5.0,
                        if focused || matches!(&row.action, Action::Save) {
                            theme::stock_accent()
                        } else {
                            theme::stock_button()
                        },
                    );
                    let text =
                        f.measure
                            .fit_line(&row.label, paint.w - 32.0, theme::size::LABEL, true);
                    Label::new(text.as_ptr(), theme::size::LABEL, theme::TINT_WHITE)
                        .bold()
                        .h(HAlign::Center)
                        .draw(body, paint);
                }
                Style::Input | Style::Date | Style::Multiline => {
                    let text = f
                        .measure
                        .fit_line(&row.label, frame.w, theme::size::LABEL, false);
                    Label::new(text.as_ptr(), theme::size::LABEL, theme::stock_text())
                        .draw(body, Rect::new(frame.x, frame.y - 47.0, frame.w, 44.0));
                    let paint = frame;
                    body.rrect(paint, 5.0, 5.0, theme::stock_field());
                    if focused {
                        body.rring(paint, 5.0, 2.0, theme::stock_select_focus());
                    }
                    let editing = if focused {
                        self.edit.as_ref().map(|(_, buffer)| {
                            let mut text = buffer.text().to_owned();
                            text.insert(buffer.caret(), '|');
                            text
                        })
                    } else {
                        None
                    };
                    let value = editing.as_deref().unwrap_or(&row.value);
                    if matches!(row.style, Style::Multiline) {
                        TextView::new(value, 28, theme::stock_text())
                            .with_measure(f.measure)
                            .max_lines(3)
                            .draw(body, paint.inset(11.0));
                    } else {
                        let text = f.measure.fit_line(value, paint.w - 22.0, 28, false);
                        Label::new(text.as_ptr(), 28, theme::stock_text()).draw(
                            body,
                            Rect::new(paint.x + 11.0, paint.y, paint.w - 22.0, paint.h),
                        );
                    }
                    if let Some(help) = row.help {
                        TextView::new(help, theme::size::LABEL, theme::stock_caption())
                            .with_measure(f.measure)
                            .max_lines(1)
                            .draw(
                                body,
                                Rect::new(frame.x, frame.y + frame.h + 9.0, frame.w, 45.0),
                            );
                    }
                }
            }
        }
        if self.invalid {
            let rect = Rect::new(X, 1000.0, W, 65.0);
            p.rrect(rect, 5.0, 5.0, theme::stock_button());
            TextView::new(
                msg::jellyfin_metadata_invalid(),
                theme::size::LABEL,
                theme::stock_text(),
            )
            .with_measure(f.measure)
            .h(HAlign::Center)
            .draw(p, rect);
        }
        for elem in self.keys() {
            if let Some(rect) = self.frame(elem) {
                let clip = if elem == BACK { Rect::FULL } else { VIEW };
                f.stop(
                    p,
                    Stop {
                        key: self.key(elem),
                        rect,
                        rest_rect: rect,
                        clip,
                        hover: Hover::Focus,
                        activate: Activate::Direct,
                    },
                );
            }
        }
    }
}
impl LogicalState for MetadataEditor {
    fn write(&self, c: &mut Canon) {
        c.u32(u32::from(self.sid.raw()))
            .str(&self.rk)
            .u32(self.binding.0)
            .u32(self.binding.1)
            .u32(self.selected)
            .str(&format!("{:?}", self.mode));
        c.option(self.doc.as_ref(), |c, doc| {
            c.bool(doc.is_movie())
                .bool(doc.can_delete())
                .str(&doc.path());
        });
        let fields = self.doc.as_ref().map(Document::fields).unwrap_or_default();
        c.seq(fields.len());
        for field in fields {
            c.str(&format!("{field:?}"))
                .str(&self.doc.as_ref().unwrap().value(&field).to_string());
        }
        c.seq(self.draft.len());
        for (field, value) in &self.draft {
            c.str(&format!("{field:?}")).str(&value.to_string());
        }
        c.option(self.edit.as_ref(), |c, (action, buffer)| {
            c.str(&format!("{action:?}"))
                .str(buffer.text())
                .u32(buffer.caret() as u32);
        });
        c.bool(self.receipt.is_some())
            .bool(self.saving)
            .bool(self.failed)
            .bool(self.invalid)
            .f32(self.scroll)
            .option(self.deletion.as_ref(), |c, dialog| dialog.write(c));
    }
    fn probe(&self, out: &mut String) {
        out.push_str("metadata_editor");
    }
}
