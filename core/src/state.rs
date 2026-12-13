use std::sync::{Arc, Mutex};

/// The grade's parameters, in the order they are applied.
///
/// Defaults reproduce the look this project shipped before any of it was
/// adjustable: saturation 1.4 and a gamma of 1.1. An unedited project therefore
/// renders exactly as it used to, which is the property that makes it safe to
/// route every frame through this.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GradeParams {
    /// Stops, applied as a power of two. 0 is unchanged.
    pub exposure: f32,
    /// Around a mid grey pivot. 1 is unchanged.
    pub contrast: f32,
    /// Toward luma. 1 is unchanged.
    pub saturation: f32,
    /// Applied as `pow(c, 1/gamma)`. 1 is unchanged.
    pub gamma: f32,
    /// Which look-up table the grade samples: 0 for none, else `1..=8` into
    /// `lut::PACK`. Applied after the four sliders, so a table can be layered on
    /// top of a hand grade.
    #[serde(default)]
    pub lut: u8,
    /// How much of the table replaces the graded picture, 0..1. Defaults to
    /// full, which is what a look from the menu means; a missing field from an
    /// older frontend therefore cannot silently disable a look.
    #[serde(default = "full_strength")]
    pub lut_strength: f32,
}

fn full_strength() -> f32 {
    1.0
}

impl GradeParams {
    /// The four floats the shaders read, in declaration order.
    pub fn to_array(&self) -> [f32; 4] {
        [self.exposure, self.contrast, self.saturation, self.gamma]
    }
}

impl Default for GradeParams {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 1.0,
            saturation: 1.4,
            gamma: 1.1,
            lut: 0,
            lut_strength: 1.0,
        }
    }
}

/// Where a clip's picture sits in the frame.
///
/// This is the beginning of compositing: a clip is a picture that can be made
/// smaller and moved, and whatever it does not cover is black until there is a
/// layer underneath to show instead.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Transform {
    /// 1.0 fills the frame; 0.5 is half as wide and half as tall.
    pub scale: f32,
    /// Offset from centre, as a fraction of the frame.
    pub offset_x: f32,
    pub offset_y: f32,
    /// Clockwise, in radians. Rotating a picture smaller than the frame is how
    /// you get a corner or an angle without black corners on a full frame.
    pub rotation: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            rotation: 0.0,
        }
    }
}

impl Transform {
    /// What the second uniform vector carries.
    pub fn to_array(&self) -> [f32; 4] {
        [self.scale, self.offset_x, self.offset_y, self.rotation]
    }
}

/// One node of a clip's effect chain.
///
/// One variant today. The chain is an ordered list rather than a single set of
/// fields because the order is the thing that stops being obvious the moment a
/// second kind of node exists.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Effect {
    Grade(GradeParams),
}

impl Effect {
    pub fn name(&self) -> &'static str {
        match self {
            Effect::Grade(_) => "Grade",
        }
    }
}

/// An edit, and its own inverse.
///
/// Every change to the document goes through one of these so it can be undone,
/// and `invert` never reads the document: each variant carries what its inverse
/// needs. That keeps undo correct when other edits have landed since.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Cut a clip in two. `before` is the clip as it was, so the inverse can
    /// name the tail it is about to remove.
    SplitClip {
        index: usize,
        before: Clip,
        at_source_ms: i64,
    },
    /// Put a split back together: restore the head and drop the tail.
    ///
    /// A split is not undone by removing the tail alone -- the head's out point
    /// was moved by the split and has to move back, which is what `before`
    /// carries.
    MergeClip {
        index: usize,
        before: Clip,
        at_source_ms: i64,
    },
    InsertClip {
        index: usize,
        clip: Clip,
    },
    DeleteClip {
        index: usize,
        before: Clip,
    },
    /// Reorder: take the clip at `from` and put it where `to` is.
    MoveClip {
        from: usize,
        to: usize,
    },
    /// Change a clip's source range. Carries both ends so the inverse is just
    /// the swap, which is why a trim does not need to know which edge moved.
    TrimClip {
        index: usize,
        before: Clip,
        after: Clip,
    },
    InsertEffect {
        clip: usize,
        at: usize,
        effect: Effect,
    },
    RemoveEffect {
        clip: usize,
        at: usize,
        effect: Effect,
    },
    SetEffect {
        clip: usize,
        at: usize,
        before: Effect,
        after: Effect,
    },
    /// Move or resize a clip's picture within the frame.
    SetTransform {
        clip: usize,
        before: Transform,
        after: Transform,
    },
}

impl Edit {
    /// The tail a split produces.
    fn split_tail(before: &Clip, at_source_ms: i64) -> Clip {
        Clip {
            in_ms: at_source_ms,
            out_ms: before.out_ms,
            effects: before.effects.clone(),
            transform: before.transform,
        }
    }

    pub fn apply(&self, s: &mut EditorState) {
        match self.clone() {
            Edit::SplitClip {
                index,
                before,
                at_source_ms,
            } => {
                if s.clips.get(index).is_some()
                    && at_source_ms > before.in_ms
                    && at_source_ms < before.out_ms
                {
                    let mut head = before.clone();
                    head.out_ms = at_source_ms;
                    s.clips[index] = head;
                    s.clips.insert(index + 1, Edit::split_tail(&before, at_source_ms));
                }
            }
            Edit::MergeClip { index, before, .. } => {
                if index + 1 < s.clips.len() {
                    s.clips.remove(index + 1);
                }
                if index < s.clips.len() {
                    s.clips[index] = before.clone();
                }
            }
            Edit::InsertClip { index, clip } => {
                let at = index.min(s.clips.len());
                s.clips.insert(at, clip);
            }
            Edit::DeleteClip { index, .. } => {
                if index < s.clips.len() {
                    s.clips.remove(index);
                }
            }
            Edit::MoveClip { from, to } => {
                if from < s.clips.len() && to < s.clips.len() {
                    let clip = s.clips.remove(from);
                    s.clips.insert(to, clip);
                }
            }
            Edit::TrimClip { index, after, .. } => {
                if let Some(slot) = s.clips.get_mut(index) {
                    *slot = after;
                }
            }
            Edit::InsertEffect { clip, at, effect } => {
                if let Some(c) = s.clips.get_mut(clip) {
                    let at = at.min(c.effects.len());
                    c.effects.insert(at, effect);
                }
            }
            Edit::RemoveEffect { clip, at, .. } => {
                if let Some(c) = s.clips.get_mut(clip) {
                    if at < c.effects.len() {
                        c.effects.remove(at);
                    }
                }
            }
            Edit::SetEffect {
                clip, at, after, ..
            } => {
                if let Some(c) = s.clips.get_mut(clip) {
                    if let Some(slot) = c.effects.get_mut(at) {
                        *slot = after;
                    }
                }
            }
            Edit::SetTransform { clip, after, .. } => {
                if let Some(c) = s.clips.get_mut(clip) {
                    c.transform = after;
                }
            }
        }
        s.refresh_duration();
        if self.changes_look() {
            s.look_version += 1;
        }
        s.dirty = true;
    }

    /// Whether applying this edit changes what a frame looks like, as opposed to
    /// where the frames come from.
    pub fn changes_look(&self) -> bool {
        matches!(
            self,
            Edit::InsertEffect { .. }
                | Edit::RemoveEffect { .. }
                | Edit::SetEffect { .. }
                | Edit::SetTransform { .. }
        )
    }

    pub fn invert(&self) -> Edit {
        match self.clone() {
            Edit::SplitClip {
                index,
                before,
                at_source_ms,
            } => Edit::MergeClip {
                index,
                before,
                at_source_ms,
            },
            Edit::MergeClip {
                index,
                before,
                at_source_ms,
            } => Edit::SplitClip {
                index,
                before,
                at_source_ms,
            },
            Edit::InsertClip { index, clip } => Edit::DeleteClip {
                index,
                before: clip,
            },
            Edit::DeleteClip { index, before } => Edit::InsertClip { index, clip: before },
            Edit::MoveClip { from, to } => Edit::MoveClip {
                from: to,
                to: from,
            },
            Edit::TrimClip {
                index,
                before,
                after,
            } => Edit::TrimClip {
                index,
                before: after,
                after: before,
            },
            Edit::InsertEffect { clip, at, effect } => Edit::RemoveEffect { clip, at, effect },
            Edit::RemoveEffect { clip, at, effect } => Edit::InsertEffect { clip, at, effect },
            Edit::SetEffect {
                clip,
                at,
                before,
                after,
            } => Edit::SetEffect {
                clip,
                at,
                before: after,
                after: before,
            },
            Edit::SetTransform {
                clip,
                before,
                after,
            } => Edit::SetTransform {
                clip,
                before: after,
                after: before,
            },
        }
    }

    /// What this edit changes, for folding.
    ///
    /// Two edits fold into one undo step only when they are the same kind of
    /// change to the same thing: dragging a corner, or one slider, or the body.
    /// Folding on identity alone made a move and a resize into a single step,
    /// and matching only on the edit's variant meant a whole drag was one step
    /// per pointer move.
    ///
    /// Real editors bound this by an explicit gesture -- `NSUndoManager` groups
    /// by event loop pass, Blender by action -- because the boundary is a
    /// pointer going down and coming up. This takes the cheaper approximation:
    /// the boundary is a change of subject. The one case it does not separate is
    /// two identical drags with nothing in between, which is a fair trade for
    /// not threading a group through every control.
    fn fold_key(&self) -> Option<(u8, usize, usize, u8)> {
        match *self {
            Edit::SetTransform {
                clip,
                before,
                after,
            } => {
                let bits = u8::from(before.scale != after.scale)
                    | (u8::from(before.offset_x != after.offset_x) << 1)
                    | (u8::from(before.offset_y != after.offset_y) << 2)
                    | (u8::from(before.rotation != after.rotation) << 3);
                (bits != 0).then_some((0, clip, 0, bits))
            }
            Edit::SetEffect {
                clip,
                at,
                before,
                after,
            } => {
                let (b, a) = match (before, after) {
                    (Effect::Grade(b), Effect::Grade(a)) => (b, a),
                };
                let bits = u8::from(b.exposure != a.exposure)
                    | (u8::from(b.contrast != a.contrast) << 1)
                    | (u8::from(b.saturation != a.saturation) << 2)
                    | (u8::from(b.gamma != a.gamma) << 3);
                (bits != 0).then_some((1, clip, at, bits))
            }
            _ => None,
        }
    }
}

#[derive(Clone, serde::Serialize)]
pub struct StateSnapshot {
    pub playing: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub fps: f64,
    /// The timeline, in order, as source ranges of the loaded file.
    pub clips: Vec<Clip>,
    /// How many edits can be undone and redone, so the UI can grey its buttons.
    pub undo_depth: usize,
    pub redo_depth: usize,
    /// The video's pixel dimensions. The preview draws it aspect-fit inside its
    /// pane, so anything that wants to place an overlay on the picture has to
    /// know the shape being fitted.
    pub video_width: u32,
    pub video_height: u32,
}

/// One segment of the loaded file, in source milliseconds.
///
/// The timeline is a list of these, so trimming and reordering the media is a
/// matter of changing the list. Clips from *different* files would need a
/// decoder per file and are not modelled here: the source is one file, and this
/// says which parts of it play, in what order.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Clip {
    pub in_ms: i64,
    pub out_ms: i64,
    /// This clip's own effect chain, applied in order.
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// Where this clip's picture sits in the frame.
    #[serde(default)]
    pub transform: Transform,
}

impl Clip {
    pub fn new(in_ms: i64, out_ms: i64) -> Self {
        Self {
            in_ms,
            out_ms,
            effects: Vec::new(),
            transform: Transform::default(),
        }
    }

    /// The grade for this clip, or the default look if it has none.
    pub fn grade(&self) -> GradeParams {
        self.effects
            .iter()
            .find_map(|e| match e {
                Effect::Grade(p) => Some(*p),
            })
            .unwrap_or_default()
    }
}

impl Clip {
    pub fn duration_ms(&self) -> i64 {
        (self.out_ms - self.in_ms).max(0)
    }

    pub fn contains(&self, source_ms: i64) -> bool {
        source_ms >= self.in_ms && source_ms < self.out_ms
    }
}

pub struct EditorState {
    pub playing: bool,
    /// Position on the *timeline*, not in the source file. The renderer works in
    /// source milliseconds and translates on the way in and out, so everything
    /// outside it can think in terms of the edit.
    pub position_ms: i64,
    /// Total length of the timeline.
    pub duration_ms: i64,
    pub fps: f64,
    /// Where a seek should land, in *source* milliseconds. Internal to the
    /// renderer's loop; `seek_to` translates before setting it.
    pub pending_seek_ms: Option<i64>,
    /// Path of the file being edited, so an export can suggest a name.
    pub video_path: String,
    /// Length of that file. Not the same as `duration_ms`, which is the length
    /// of the *timeline* once clips have been cut, moved or removed.
    pub source_duration_ms: i64,
    pub video_width: u32,
    pub video_height: u32,
    /// The edit itself. Empty means the whole file, which is what a freshly
    /// opened clip gets.
    pub clips: Vec<Clip>,
    /// The export in flight or the last one to finish.
    pub export: Option<ExportJob>,
    /// Edits that can be undone, oldest first, and edits that can be redone.
    /// Each carries the gesture group it belongs to, because that -- not the
    /// shape of the edit -- is the true boundary of an undo step.
    undo: Vec<(u64, Edit)>,
    redo: Vec<(u64, Edit)>,
    /// The gesture in progress. The frontend opens one when a pointer goes down
    /// on something draggable, which is what NSUndoManager's `groupsByEvent`
    /// and Blender's undo steps are both approximating.
    undo_group: u64,
    /// Bumped whenever an edit changes what a frame should look like.
    ///
    /// Graded frames live in the renderer's ring. An effect change makes every
    /// one of them stale, and without this the ring goes on serving the old look
    /// until each frame happens to be decoded again -- which is why a grade
    /// appeared to apply itself only after scrubbing back and forth a few times.
    pub look_version: u64,
    /// Set when something changed that the UI has not been told about yet.
    pub dirty: bool,
}

/// Where an export has got to.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportStage {
    Idle,
    Running,
    /// Written, not yet checked.
    ///
    /// Distinct from Running on purpose: the render loop starts an export when
    /// the stage is Running, so reporting a finished-but-unverified export as
    /// Running started a second one, which overwrote the file the first had just
    /// written.
    Verifying,
    Done,
    Failed,
    Cancelled,
}

/// Export progress as reported to the UI.
#[derive(Clone, serde::Serialize)]
pub struct ExportProgress {
    pub stage: ExportStage,
    pub frames_done: u64,
    pub frames_total: u64,
    pub fps: f64,
    pub output: String,
    pub error: Option<String>,
}

pub struct ExportJob {
    pub output: String,
    pub frames_done: u64,
    /// Estimated from the duration, so the bar has somewhere to go. The real
    /// count is whatever the decoder produces.
    pub frames_total: u64,
    pub fps: f64,
    pub stage: ExportStage,
    pub error: Option<String>,
    /// Set by the UI to ask the render loop to stop early.
    pub cancel: bool,
}

impl ExportJob {
    pub fn progress(&self) -> ExportProgress {
        ExportProgress {
            stage: self.stage,
            frames_done: self.frames_done,
            frames_total: self.frames_total,
            fps: self.fps,
            output: self.output.clone(),
            error: self.error.clone(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.stage == ExportStage::Running
    }
}

impl EditorState {
    pub fn new() -> Self {
        Self {
            playing: true,
            position_ms: 0,
            duration_ms: 0,
            fps: 30.0,
            pending_seek_ms: None,
            video_path: String::new(),
            source_duration_ms: 0,
            video_width: 0,
            video_height: 0,
            clips: Vec::new(),
            export: None,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_group: 0,
            look_version: 0,
            dirty: false,
        }
    }

    /// Open a new gesture. Everything pushed until the next one folds together.
    ///
    /// Called when a pointer goes down on a handle or a slider. This is the
    /// model the good ones use: the boundary of an undo step is the gesture, not
    /// the shape of the change, so two identical drags in a row are two steps
    /// and a single drag is one, whatever it touches on the way.
    pub fn begin_undo_group(&mut self) {
        self.undo_group = self.undo_group.wrapping_add(1);
    }

    /// Apply an edit, and remember how to undo it.
    ///
    /// Folds into the edit before it only when it belongs to the same gesture
    /// *and* changes the same thing, so a drag that moves and then, in the same
    /// gesture, resizes is still two steps if the user meant two things.
    pub fn push_edit(&mut self, edit: Edit) {
        let folded = match (self.undo.last_mut(), edit.fold_key()) {
            (Some((group, prev)), Some(key))
                if *group == self.undo_group && prev.fold_key() == Some(key) =>
            {
                match (prev, &edit) {
                    (Edit::SetEffect { after: slot, .. }, Edit::SetEffect { after, .. }) => {
                        *slot = *after
                    }
                    (Edit::SetTransform { after: slot, .. }, Edit::SetTransform { after, .. }) => {
                        *slot = *after
                    }
                    _ => {}
                }
                true
            }
            _ => false,
        };
        if !folded {
            let group = self.undo_group;
            self.undo.push((group, edit.clone()));
        }
        edit.apply(self);
        self.redo.clear();
    }

    pub fn undo(&mut self) -> bool {
        if let Some((group, edit)) = self.undo.pop() {
            let inverse = edit.invert();
            inverse.apply(self);
            self.redo.push((group, edit));
            // An edit made after an undo starts a new step rather than folding
            // into whatever the undo exposed.
            self.undo_group = self.undo_group.wrapping_add(1);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some((group, edit)) = self.redo.pop() {
            edit.apply(self);
            self.undo.push((group, edit));
            self.undo_group = self.undo_group.wrapping_add(1);
            true
        } else {
            false
        }
    }

    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }

    /// The clip playing at a source position, if any.
    pub fn clip_index_for_source(&self, source_ms: i64) -> Option<usize> {
        self.clips.iter().position(|c| c.contains(source_ms))
    }

    /// One clip covering everything, for a file nobody has cut yet.
    pub fn reset_timeline(&mut self, source_duration_ms: i64) {
        self.clips = vec![Clip::new(0, source_duration_ms.max(0))];
        self.refresh_duration();
        self.position_ms = 0;
    }

    /// How many frames the timeline asks for.
    ///
    /// Derived from the clips rather than read from `duration_ms`, so it is the
    /// authority on the question even if that field is ever wrong. The export is
    /// checked against this: a walk that stops early otherwise verifies clean,
    /// because asking whether what was written is readable says nothing about
    /// whether all of it was written.
    pub fn expected_frames(&self) -> u64 {
        let ms: i64 = self.clips.iter().map(|c| c.duration_ms()).sum();
        ((ms.max(0) as f64 / 1000.0) * self.fps).round() as u64
    }

    /// Recompute the timeline length from the clips.
    pub fn refresh_duration(&mut self) {
        self.duration_ms = self.clips.iter().map(|c| c.duration_ms()).sum();
        if self.position_ms > self.duration_ms {
            self.position_ms = self.duration_ms;
        }
    }

    /// Where a timeline position lands in the source, and which clip it is in.
    pub fn source_for_timeline(&self, timeline_ms: i64) -> Option<(usize, i64)> {
        let mut start = 0;
        for (i, clip) in self.clips.iter().enumerate() {
            let end = start + clip.duration_ms();
            if timeline_ms < end {
                return Some((i, clip.in_ms + (timeline_ms - start).max(0)));
            }
            start = end;
        }
        // Past the end: the last frame of the last clip.
        self.clips
            .last()
            .map(|c| (self.clips.len() - 1, (c.out_ms - 1).max(c.in_ms)))
    }

    /// Where a source position sits on the timeline.
    pub fn timeline_for_source(&self, source_ms: i64) -> i64 {
        let mut start = 0;
        for clip in &self.clips {
            if clip.contains(source_ms) {
                return start + (source_ms - clip.in_ms);
            }
            start += clip.duration_ms();
        }
        // Before the first clip, or past the last: clamp to the nearest end.
        if let Some(first) = self.clips.first() {
            if source_ms < first.in_ms {
                return 0;
            }
        }
        0.max(start - 1)
    }

    /// The clip an export should be reading at this source position, or the one
    /// that comes after it when the position has run past the end.
    pub fn next_clip_in(&self, source_ms: i64) -> Option<i64> {
        for (i, clip) in self.clips.iter().enumerate() {
            if clip.contains(source_ms) {
                return None;
            }
            if source_ms < clip.in_ms {
                return Some(clip.in_ms);
            }
            let _ = i;
        }
        None
    }

    pub fn snapshot(&self) -> StateSnapshot {
        StateSnapshot {
            playing: self.playing,
            position_ms: self.position_ms,
            duration_ms: self.duration_ms,
            fps: self.fps,
            clips: self.clips.clone(),
            undo_depth: self.undo.len(),
            redo_depth: self.redo.len(),
            video_width: self.video_width,
            video_height: self.video_height,
        }
    }
}

pub type SharedState = Arc<Mutex<EditorState>>;

pub fn new_shared() -> SharedState {
    Arc::new(Mutex::new(EditorState::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_clips() -> EditorState {
        let mut s = EditorState::new();
        s.clips = vec![Clip::new(0, 1000), Clip::new(2000, 3000), Clip::new(5000, 6000)];
        s.refresh_duration();
        s
    }

    #[test]
    fn splitting_and_undoing_leaves_the_timeline_as_it_was() {
        let mut s = three_clips();
        let before = s.clips.clone();
        let clip = s.clips[0].clone();
        s.push_edit(Edit::SplitClip {
            index: 0,
            before: clip,
            at_source_ms: 400,
        });
        assert_eq!(s.clips.len(), 4);
        assert_eq!(s.clips[0].out_ms, 400);
        assert_eq!(s.clips[1].in_ms, 400);
        assert_eq!(s.duration_ms, 3000);

        assert!(s.undo());
        assert_eq!(s.clips, before);
        assert!(s.redo());
        assert_eq!(s.clips.len(), 4);
    }

    #[test]
    fn deleting_a_clip_and_undoing_puts_it_back_in_place() {
        let mut s = three_clips();
        let before = s.clips.clone();
        let removed = s.clips[1].clone();
        s.push_edit(Edit::DeleteClip {
            index: 1,
            before: removed,
        });
        assert_eq!(s.clips.len(), 2);
        assert_eq!(s.duration_ms, 2000);
        assert!(s.undo());
        assert_eq!(s.clips, before);
    }

    #[test]
    fn a_slider_drag_is_one_undo_step() {
        let mut s = three_clips();
        s.clips[0].effects = vec![Effect::Grade(GradeParams::default())];
        for exposure in [0.25, 0.5, 0.9] {
            let before = s.clips[0].effects[0];
            s.push_edit(Edit::SetEffect {
                clip: 0,
                at: 0,
                before,
                after: Effect::Grade(GradeParams {
                    exposure,
                    ..Default::default()
                }),
            });
        }
        assert_eq!(s.clips[0].grade().exposure, 0.9);
        // Three moves of one slider, and one thing to undo.
        assert_eq!(s.undo_depth(), 1);
        assert!(s.undo());
        assert_eq!(s.clips[0].grade().exposure, 0.0);
    }

    #[test]
    fn timeline_and_source_positions_map_both_ways() {
        let s = three_clips();
        // 1500 ms into the timeline is 500 ms into the second clip's source.
        assert_eq!(s.source_for_timeline(1500), Some((1, 2500)));
        // The round trip is the property that matters: any timeline position
        // maps to a source position that maps back to it.
        for timeline in [0, 500, 999, 1000, 1500, 2999] {
            let (_, source) = s.source_for_timeline(timeline).expect("in range");
            assert_eq!(s.timeline_for_source(source), timeline, "at {timeline}");
        }
        assert_eq!(s.timeline_for_source(2500), 1500);
        // A gap in the source between clips is not on the timeline at all.
        assert_eq!(s.clip_index_for_source(1500), None);
    }

    #[test]
    fn the_default_grade_is_the_look_that_was_always_there() {
        let g = GradeParams::default();
        assert_eq!(g.to_array(), [0.0, 1.0, 1.4, 1.1]);
        // A clip with no effects grades with the default.
        assert_eq!(Clip::new(0, 100).grade(), g);
    }
}

#[cfg(test)]
mod edit_tests {
    use super::*;

    fn three() -> EditorState {
        let mut s = EditorState::new();
        s.clips = vec![Clip::new(0, 1000), Clip::new(2000, 3000), Clip::new(5000, 6000)];
        s.refresh_duration();
        s
    }

    #[test]
    fn moving_a_clip_and_undoing_puts_the_order_back() {
        let mut s = three();
        let before = s.clips.clone();
        s.push_edit(Edit::MoveClip { from: 0, to: 2 });
        assert_eq!(s.clips[2].in_ms, 0);
        assert_eq!(s.clips[0].in_ms, 2000);
        assert_eq!(s.duration_ms, 3000);
        assert!(s.undo());
        assert_eq!(s.clips, before);
    }

    #[test]
    fn trimming_and_undoing_restores_both_ends() {
        let mut s = three();
        let before = s.clips.clone();
        let original = s.clips[0].clone();
        let mut trimmed = original.clone();
        trimmed.in_ms = 250;
        trimmed.out_ms = 800;
        s.push_edit(Edit::TrimClip {
            index: 0,
            before: original,
            after: trimmed,
        });
        assert_eq!(s.clips[0].duration_ms(), 550);
        assert_eq!(s.duration_ms, 2550);
        assert!(s.undo());
        assert_eq!(s.clips, before);
    }

    #[test]
    fn a_clip_carries_its_effects_through_a_move_and_a_trim() {
        let mut s = three();
        s.clips[0].effects = vec![Effect::Grade(GradeParams {
            exposure: 1.0,
            ..Default::default()
        })];
        let moving = s.clips[0].clone();
        s.push_edit(Edit::MoveClip { from: 0, to: 1 });
        assert_eq!(s.clips[1].effects, moving.effects);
        let mut trimmed = s.clips[1].clone();
        trimmed.out_ms -= 100;
        let original = s.clips[1].clone();
        s.push_edit(Edit::TrimClip {
            index: 1,
            before: original,
            after: trimmed,
        });
        assert_eq!(s.clips[1].grade().exposure, 1.0);
    }
}

#[cfg(test)]
mod transform_tests {
    use super::*;

    #[test]
    fn a_transform_undoes_to_where_it_was() {
        let mut s = EditorState::new();
        s.clips = vec![Clip::new(0, 1000)];
        s.refresh_duration();
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before: Transform::default(),
            after: Transform {
                scale: 0.5,
                offset_x: 0.25,
                offset_y: -0.25,
                rotation: 0.25,
            },
        });
        assert_eq!(s.clips[0].transform.scale, 0.5);
        assert_eq!(s.look_version, 1);
        assert!(s.undo());
        assert_eq!(s.clips[0].transform, Transform::default());
        // A transform changes what a frame looks like, like any other grading
        // edit, so the ring has to be told.
        assert_eq!(s.look_version, 2);
    }

    #[test]
    fn a_transform_survives_a_split() {
        let mut s = EditorState::new();
        s.clips = vec![Clip::new(0, 1000)];
        s.clips[0].transform.scale = 0.5;
        s.refresh_duration();
        let before = s.clips[0].clone();
        s.push_edit(Edit::SplitClip {
            index: 0,
            before,
            at_source_ms: 400,
        });
        assert_eq!(s.clips[0].transform.scale, 0.5);
        assert_eq!(s.clips[1].transform.scale, 0.5);
    }
}

#[cfg(test)]
mod undo_granularity_tests {
    use super::*;

    fn one_clip() -> EditorState {
        let mut s = EditorState::new();
        s.clips = vec![Clip::new(0, 1000)];
        s.refresh_duration();
        s
    }

    #[test]
    fn a_handle_drag_is_one_undo_step() {
        let mut s = one_clip();
        for scale in [0.9, 0.8, 0.7, 0.6] {
            let before = s.clips[0].transform;
            s.push_edit(Edit::SetTransform {
                clip: 0,
                before,
                after: Transform {
                    scale,
                    ..before
                },
            });
        }
        assert_eq!(s.clips[0].transform.scale, 0.6);
        // Four gestures' worth of events, one thing to undo.
        assert_eq!(s.undo_depth(), 1);
        assert!(s.undo());
        assert_eq!(s.clips[0].transform.scale, 1.0);
    }

    #[test]
    fn moving_and_scaling_are_separate_undo_steps() {
        let mut s = one_clip();
        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                scale: 0.5,
                ..before
            },
        });
        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                offset_x: 0.25,
                ..before
            },
        });
        // Different gestures, even on the same clip: two steps.
        assert_eq!(s.undo_depth(), 2);
        assert!(s.undo());
        assert_eq!(s.clips[0].transform.offset_x, 0.0);
        assert_eq!(s.clips[0].transform.scale, 0.5);
    }

    #[test]
    fn a_scale_drag_does_not_swallow_a_later_one() {
        let mut s = one_clip();
        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                scale: 0.5,
                ..before
            },
        });
        // Something else happens in between, so the next drag is its own step.
        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                rotation: 0.5,
                ..before
            },
        });
        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                scale: 0.25,
                ..before
            },
        });
        assert_eq!(s.undo_depth(), 3);
    }
}

#[cfg(test)]
mod gesture_tests {
    use super::*;

    fn one_clip() -> EditorState {
        let mut s = EditorState::new();
        s.clips = vec![Clip::new(0, 1000)];
        s.refresh_duration();
        s
    }

    fn set_scale(s: &mut EditorState, scale: f32) {
        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform { scale, ..before },
        });
    }

    #[test]
    fn two_identical_drags_in_a_row_are_two_steps() {
        let mut s = one_clip();

        // First drag: pointer down, four moves, pointer up.
        s.begin_undo_group();
        for scale in [0.9, 0.8, 0.7, 0.6] {
            set_scale(&mut s, scale);
        }

        // Second drag, same thing again. Without a group this folded into the
        // first, which is the case the gesture boundary exists to separate.
        s.begin_undo_group();
        for scale in [0.5, 0.4] {
            set_scale(&mut s, scale);
        }

        assert_eq!(s.undo_depth(), 2);
        assert!(s.undo());
        assert_eq!(s.clips[0].transform.scale, 0.6);
        assert!(s.undo());
        assert_eq!(s.clips[0].transform.scale, 1.0);
    }

    #[test]
    fn a_drag_that_moves_and_then_resizes_is_one_step_per_subject() {
        let mut s = one_clip();
        s.begin_undo_group();

        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                offset_x: 0.1,
                ..before
            },
        });
        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                offset_x: 0.2,
                ..before
            },
        });
        assert_eq!(s.undo_depth(), 1, "two moves in one gesture fold");

        let before = s.clips[0].transform;
        s.push_edit(Edit::SetTransform {
            clip: 0,
            before,
            after: Transform {
                scale: 0.5,
                ..before
            },
        });
        assert_eq!(s.undo_depth(), 2, "a resize is a different subject");
    }

    #[test]
    fn an_edit_after_an_undo_does_not_fold_into_the_restored_past() {
        let mut s = one_clip();
        s.begin_undo_group();
        set_scale(&mut s, 0.5);
        s.begin_undo_group();
        set_scale(&mut s, 0.25);
        assert!(s.undo());
        assert_eq!(s.clips[0].transform.scale, 0.5);

        // Undo left the group open on the older edit; a new drag must not add
        // itself to it.
        set_scale(&mut s, 0.9);
        assert_eq!(s.undo_depth(), 2);
        assert!(s.undo());
        assert_eq!(s.clips[0].transform.scale, 0.5);
    }
}
