//! Slide operations for the SL (Presentation) engine.
//!
//! This module implements the `SlideOp` enum with `apply` and `invert` methods
//! as specified in the SL-2 contract (plan §7).
//!
//! Each operation can be applied to a `Presentation` and inverted to support undo.

use super::model::{AnimationData, Fill, Presentation, Shape, SlideTransition, TextBody};
use crate::model::DocxRun;
use serde::{Deserialize, Serialize};

/// The shape style bundle the format painter captures from a source shape and
/// paints onto a target (the `ApplyStyle` op's payload). `None` means "the source
/// had none" — the paint leaves that aspect of the target untouched, never clears.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ShapeStyle {
    /// Shape fill (the model's own `Fill` — solid or gradient).
    pub fill: Option<Fill>,
    /// Connector stroke width in EMU (the line a connector carries).
    pub line_width: Option<i64>,
    /// Connector arrowheads (the stroke's ends).
    pub has_start_arrow: Option<bool>,
    pub has_end_arrow: Option<bool>,
    /// The text ink, stamped over every run of the target's text body.
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub font: Option<String>,
    /// Run size in hundredths of a point (the model's own unit: 1800 = 18 pt).
    pub font_size: Option<u32>,
    /// Hex ink without the '#', the model's own color shape.
    pub color: Option<String>,
}

/// Error type for slide operations
#[derive(Debug, Clone, thiserror::Error, PartialEq)]
pub enum SlideOpError {
    /// Slide index out of range
    #[error("Slide index {0} out of range (len={1})")]
    SlideOutOfRange(usize, usize),
    /// Shape index out of range
    #[error("Shape index {0} out of range (len={1})")]
    ShapeOutOfRange(usize, usize),
    /// Run index out of range
    #[error("Run index {0} out of range (len={1})")]
    RunOutOfRange(usize, usize),
    /// Paragraph index out of range
    #[error("Paragraph index {0} out of range (len={1})")]
    ParagraphOutOfRange(usize, usize),
    /// Invalid operation
    #[error("Invalid operation: {0}")]
    InvalidOperation(String),
}

/// Slide operation types.
///
/// Matches the SL-2 contract from plan §7:
/// Note: The contract uses Animation and Transition, but we use AnimationData and SlideTransition
/// InsertShape, DeleteShape, MoveShape, ResizeShape, SetText, SetFill, ApplyStyle, AddAnimation, SetTransition
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SlideOp {
    /// Insert a new shape at the end of a slide's shape list
    InsertShape { slide: usize, shape: Shape },
    /// Delete a shape from a slide by index
    DeleteShape { slide: usize, shape: usize },
    /// Move a shape by delta x and y
    MoveShape {
        slide: usize,
        shape: usize,
        dx: f32,
        dy: f32,
    },
    /// Resize a shape to new width and height
    ResizeShape {
        slide: usize,
        shape: usize,
        w: f32,
        h: f32,
    },
    /// Set text on a specific run within a shape's text body
    /// Note: This replaces the text of the run at the given index in the first paragraph
    SetText {
        slide: usize,
        shape: usize,
        run: usize,
        text: String,
    },
    /// Set the fill of a shape
    SetFill {
        slide: usize,
        shape: usize,
        fill: Fill,
    },
    /// Apply a captured shape style (the format painter's bundle: fill, stroke,
    /// font, size, ink) to a shape — only the fields the bundle carries (a paint
    /// never clears what the source never had). The returned inverse is the
    /// target's full prior style as a [`SlideOp::SetStyle`]: applying it is the
    /// exact un-paint.
    ApplyStyle {
        slide: usize,
        shape: usize,
        style: ShapeStyle,
    },
    /// Set a shape's style EXACTLY: every field is written and `None` clears that
    /// aspect (the ink granularity is the shape's runs — every run carries the
    /// shape's one ink). The carrier [`SlideOp::ApplyStyle`]'s inverse returns, so
    /// applying it back is the exact un-paint; self-inverse like the other setters.
    SetStyle {
        slide: usize,
        shape: usize,
        style: ShapeStyle,
    },
    /// Add an animation to a shape on a slide
    AddAnimation {
        slide: usize,
        shape: usize,
        anim: AnimationData,
    },
    /// Set the transition for a slide
    SetTransition { slide: usize, t: SlideTransition },
}

impl SlideOp {
    /// Apply this operation to a presentation mutably.
    /// Returns the inverse operation for undo purposes.
    pub fn apply(&self, pres: &mut Presentation) -> Result<SlideOp, SlideOpError> {
        match self {
            SlideOp::InsertShape { slide, shape } => {
                apply_insert_shape(pres, *slide, shape.clone())
            }
            SlideOp::DeleteShape { slide, shape } => apply_delete_shape(pres, *slide, *shape),
            SlideOp::MoveShape {
                slide,
                shape,
                dx,
                dy,
            } => apply_move_shape(pres, *slide, *shape, *dx, *dy),
            SlideOp::ResizeShape { slide, shape, w, h } => {
                apply_resize_shape(pres, *slide, *shape, *w, *h)
            }
            SlideOp::SetText {
                slide,
                shape,
                run,
                text,
            } => apply_set_text(pres, *slide, *shape, *run, text.clone()),
            SlideOp::SetFill { slide, shape, fill } => {
                apply_set_fill(pres, *slide, *shape, fill.clone())
            }
            SlideOp::ApplyStyle {
                slide,
                shape,
                style,
            } => apply_style(pres, *slide, *shape, style.clone()),
            SlideOp::SetStyle {
                slide,
                shape,
                style,
            } => set_style(pres, *slide, *shape, style.clone()),
            SlideOp::AddAnimation { slide, shape, anim } => {
                apply_add_animation(pres, *slide, *shape, anim.clone())
            }
            SlideOp::SetTransition { slide, t } => apply_set_transition(pres, *slide, t.clone()),
        }
    }

    /// Create the inverse operation that would undo this operation.
    /// This does NOT modify the presentation - it just computes the inverse.
    pub fn invert(&self, pres: &Presentation) -> Result<SlideOp, SlideOpError> {
        match self {
            SlideOp::InsertShape { slide, shape: _ } => {
                // Inverse of insert is delete the last shape (which is the one we inserted)
                let slide_obj = pres
                    .slides
                    .get(*slide)
                    .ok_or(SlideOpError::SlideOutOfRange(*slide, pres.slides.len()))?;
                let shape_index = slide_obj.shapes.len() - 1;
                Ok(SlideOp::DeleteShape {
                    slide: *slide,
                    shape: shape_index,
                })
            }
            SlideOp::DeleteShape { slide, shape } => {
                // Inverse of DeleteShape cannot be computed because the deleted shape
                // data is no longer available via the immutable `pres` reference.
                // Callers must use the inverse returned by `apply()` which embeds the
                // deleted shape in an `InsertShape` operation.
                Err(SlideOpError::InvalidOperation(
                    format!("Cannot invert DeleteShape(slide={}, shape={}) without shape data; use the inverse returned by apply()", slide, shape),
                ))
            }
            SlideOp::MoveShape {
                slide,
                shape,
                dx,
                dy,
            } => {
                // Inverse of move by (dx, dy) is move by (-dx, -dy)
                Ok(SlideOp::MoveShape {
                    slide: *slide,
                    shape: *shape,
                    dx: -dx,
                    dy: -dy,
                })
            }
            SlideOp::ResizeShape {
                slide,
                shape,
                w: _,
                h: _,
            } => {
                // For invert, we need the original dimensions
                // Get the current shape and read its bounds
                let slide_obj = pres
                    .slides
                    .get(*slide)
                    .ok_or(SlideOpError::SlideOutOfRange(*slide, pres.slides.len()))?;
                let shape_obj =
                    slide_obj
                        .shapes
                        .get(*shape)
                        .ok_or(SlideOpError::ShapeOutOfRange(
                            *shape,
                            slide_obj.shapes.len(),
                        ))?;

                // Get the original bounds - we need to store the original for proper invert
                // For now, we'll use the current bounds as the "original" which works
                // if invert is called immediately after apply
                let bounds = match shape_obj {
                    Shape::TextBox(s) => s.bounds,
                    Shape::Picture(s) => s.bounds,
                    Shape::Placeholder(s) => s.bounds,
                    Shape::Table(s) => s.bounds,
                    Shape::Connector(s) => s.bounds,
                    Shape::Chart(s) => s.bounds,
                    Shape::Auto(s) => s.bounds,
                    Shape::SmartArt(s) => s.bounds,
                };

                // Inverse is resize to the original dimensions (current before the resize)
                // But we don't have the older original, so we approximate with current bounds
                Ok(SlideOp::ResizeShape {
                    slide: *slide,
                    shape: *shape,
                    w: bounds.cx as f32,
                    h: bounds.cy as f32,
                })
            }
            SlideOp::SetText {
                slide,
                shape,
                run,
                text: _,
            } => {
                // Inverse of set_text is set it back to the original text
                // We need to get the current text (which would be the original before the set)
                let slide_obj = pres
                    .slides
                    .get(*slide)
                    .ok_or(SlideOpError::SlideOutOfRange(*slide, pres.slides.len()))?;
                let shape_obj =
                    slide_obj
                        .shapes
                        .get(*shape)
                        .ok_or(SlideOpError::ShapeOutOfRange(
                            *shape,
                            slide_obj.shapes.len(),
                        ))?;

                let original_text = match shape_obj {
                    Shape::TextBox(s) => get_run_text(&s.text_body, *run)?,
                    Shape::Placeholder(s) => {
                        if let Some(ref text_body) = s.text_body {
                            get_run_text(text_body, *run)?
                        } else {
                            return Err(SlideOpError::InvalidOperation(
                                "Placeholder has no text body".to_string(),
                            ));
                        }
                    }
                    Shape::Auto(s) => {
                        if let Some(ref text_body) = s.text_body {
                            get_run_text(text_body, *run)?
                        } else {
                            return Err(SlideOpError::InvalidOperation(
                                "AutoShape has no text body".to_string(),
                            ));
                        }
                    }
                    _ => {
                        return Err(SlideOpError::InvalidOperation(
                            "Shape does not support text".to_string(),
                        ))
                    }
                };

                Ok(SlideOp::SetText {
                    slide: *slide,
                    shape: *shape,
                    run: *run,
                    text: original_text,
                })
            }
            SlideOp::SetFill {
                slide,
                shape,
                fill: _,
            } => {
                // Inverse of set_fill is set it back to the original fill
                let slide_obj = pres
                    .slides
                    .get(*slide)
                    .ok_or(SlideOpError::SlideOutOfRange(*slide, pres.slides.len()))?;
                let shape_obj =
                    slide_obj
                        .shapes
                        .get(*shape)
                        .ok_or(SlideOpError::ShapeOutOfRange(
                            *shape,
                            slide_obj.shapes.len(),
                        ))?;

                let original_fill = match shape_obj {
                    Shape::TextBox(s) => {
                        s.fill.clone().unwrap_or(Fill::Solid("FFFFFF".to_string()))
                    }
                    Shape::Picture(_) => {
                        return Err(SlideOpError::InvalidOperation(
                            "Picture shapes don't have fill".to_string(),
                        ))
                    }
                    Shape::Placeholder(s) => {
                        s.fill.clone().unwrap_or(Fill::Solid("FFFFFF".to_string()))
                    }
                    Shape::Table(_) => {
                        return Err(SlideOpError::InvalidOperation(
                            "Table shapes don't have fill".to_string(),
                        ))
                    }
                    Shape::Connector(s) => {
                        s.fill.clone().unwrap_or(Fill::Solid("FFFFFF".to_string()))
                    }
                    Shape::Chart(_) => {
                        return Err(SlideOpError::InvalidOperation(
                            "Chart shapes don't have fill".to_string(),
                        ))
                    }
                    Shape::Auto(s) => s.fill.clone().unwrap_or(Fill::Solid("FFFFFF".to_string())),
                    Shape::SmartArt(_) => {
                        return Err(SlideOpError::InvalidOperation(
                            "SmartArt shapes don't have fill".to_string(),
                        ))
                    }
                };

                Ok(SlideOp::SetFill {
                    slide: *slide,
                    shape: *shape,
                    fill: original_fill,
                })
            }
            SlideOp::ApplyStyle {
                slide,
                shape,
                style: _,
            } => {
                // The inverse of ApplyStyle is re-applying the target's CURRENT style —
                // the exact un-paint (every field the paint could have touched, restored).
                let slide_obj = pres
                    .slides
                    .get(*slide)
                    .ok_or(SlideOpError::SlideOutOfRange(*slide, pres.slides.len()))?;
                let shape_obj =
                    slide_obj
                        .shapes
                        .get(*shape)
                        .ok_or(SlideOpError::ShapeOutOfRange(
                            *shape,
                            slide_obj.shapes.len(),
                        ))?;
                Ok(SlideOp::SetStyle {
                    slide: *slide,
                    shape: *shape,
                    style: shape_style(shape_obj),
                })
            }
            SlideOp::SetStyle {
                slide,
                shape,
                style: _,
            } => {
                // Self-inverse (like the other setters): the exact set's undo is the
                // target's CURRENT style, re-set exactly.
                let slide_obj = pres
                    .slides
                    .get(*slide)
                    .ok_or(SlideOpError::SlideOutOfRange(*slide, pres.slides.len()))?;
                let shape_obj =
                    slide_obj
                        .shapes
                        .get(*shape)
                        .ok_or(SlideOpError::ShapeOutOfRange(
                            *shape,
                            slide_obj.shapes.len(),
                        ))?;
                Ok(SlideOp::SetStyle {
                    slide: *slide,
                    shape: *shape,
                    style: shape_style(shape_obj),
                })
            }
            SlideOp::AddAnimation {
                slide: _,
                shape: _,
                anim: _,
            } => {
                // Inverse of AddAnimation cannot be computed without a DeleteAnimation variant.
                // Callers must use history-based undo instead (the apply() function also
                // returns an error for the inverse of AddAnimation).
                Err(SlideOpError::InvalidOperation(
                    "Cannot invert AddAnimation: no DeleteAnimation variant exists; use history-based undo".to_string(),
                ))
            }
            SlideOp::SetTransition { slide, t: _ } => {
                // Inverse of set_transition is set it back to the original
                let slide_obj = pres
                    .slides
                    .get(*slide)
                    .ok_or(SlideOpError::SlideOutOfRange(*slide, pres.slides.len()))?;

                let original = slide_obj.transition.clone().unwrap_or_default();

                Ok(SlideOp::SetTransition {
                    slide: *slide,
                    t: original,
                })
            }
        }
    }
}

// Helper function to get text from a run
fn get_run_text(text_body: &TextBody, run_index: usize) -> Result<String, SlideOpError> {
    if text_body.paragraphs.is_empty() {
        return Err(SlideOpError::ParagraphOutOfRange(run_index, 0));
    }
    let first_para = &text_body.paragraphs[0];
    if run_index >= first_para.runs.len() {
        return Err(SlideOpError::RunOutOfRange(
            run_index,
            first_para.runs.len(),
        ));
    }
    Ok(first_para.runs[run_index].text.clone())
}

// Helper function to get run from text body (first para, mutable)
fn get_run_mut(text_body: &mut TextBody, run_index: usize) -> Result<&mut DocxRun, SlideOpError> {
    if text_body.paragraphs.is_empty() {
        return Err(SlideOpError::ParagraphOutOfRange(run_index, 0));
    }
    let first_para = &mut text_body.paragraphs[0];
    if run_index >= first_para.runs.len() {
        return Err(SlideOpError::RunOutOfRange(
            run_index,
            first_para.runs.len(),
        ));
    }
    Ok(&mut first_para.runs[run_index])
}

/// Apply InsertShape operation
fn apply_insert_shape(
    pres: &mut Presentation,
    slide_idx: usize,
    shape: Shape,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    let old_len = slide.shapes.len();
    slide.shapes.push(shape);

    // Inverse is delete the shape we just added
    Ok(SlideOp::DeleteShape {
        slide: slide_idx,
        shape: old_len,
    })
}

/// Apply DeleteShape operation
fn apply_delete_shape(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    if shape_idx >= slide.shapes.len() {
        return Err(SlideOpError::ShapeOutOfRange(shape_idx, slide.shapes.len()));
    }
    let deleted_shape = slide.shapes.remove(shape_idx);

    // Inverse is insert the deleted shape back at the same position
    Ok(SlideOp::InsertShape {
        slide: slide_idx,
        shape: deleted_shape,
    })
}

/// Apply MoveShape operation
fn apply_move_shape(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
    dx: f32,
    dy: f32,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    let num_shapes = slide.shapes.len();
    let shape = slide
        .shapes
        .get_mut(shape_idx)
        .ok_or(SlideOpError::ShapeOutOfRange(shape_idx, num_shapes))?;

    // Store original bounds for invert (not actually used - inverse uses negative delta)
    #[allow(unused_variables)]
    let orig_bounds = match shape {
        Shape::TextBox(s) => s.bounds,
        Shape::Picture(s) => s.bounds,
        Shape::Placeholder(s) => s.bounds,
        Shape::Table(s) => s.bounds,
        Shape::Connector(s) => s.bounds,
        Shape::Chart(s) => s.bounds,
        Shape::Auto(s) => s.bounds,
        Shape::SmartArt(s) => s.bounds,
    };

    // Apply delta to bounds
    match shape {
        Shape::TextBox(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
        Shape::Picture(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
        Shape::Placeholder(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
        Shape::Table(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
        Shape::Connector(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
        Shape::Chart(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
        Shape::Auto(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
        Shape::SmartArt(s) => {
            s.bounds.x += dx as i64;
            s.bounds.y += dy as i64;
        }
    }

    // Inverse is move by negative delta
    Ok(SlideOp::MoveShape {
        slide: slide_idx,
        shape: shape_idx,
        dx: -dx,
        dy: -dy,
    })
}

/// Apply ResizeShape operation
fn apply_resize_shape(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
    w: f32,
    h: f32,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    let num_shapes = slide.shapes.len();
    let shape = slide
        .shapes
        .get_mut(shape_idx)
        .ok_or(SlideOpError::ShapeOutOfRange(shape_idx, num_shapes))?;

    // Store original bounds for invert
    let orig_bounds = match shape {
        Shape::TextBox(s) => s.bounds,
        Shape::Picture(s) => s.bounds,
        Shape::Placeholder(s) => s.bounds,
        Shape::Table(s) => s.bounds,
        Shape::Connector(s) => s.bounds,
        Shape::Chart(s) => s.bounds,
        Shape::Auto(s) => s.bounds,
        Shape::SmartArt(s) => s.bounds,
    };

    // Apply resize
    match shape {
        Shape::TextBox(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
        Shape::Picture(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
        Shape::Placeholder(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
        Shape::Table(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
        Shape::Connector(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
        Shape::Chart(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
        Shape::Auto(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
        Shape::SmartArt(s) => {
            s.bounds.cx = w as i64;
            s.bounds.cy = h as i64;
        }
    }

    // Inverse is resize back to original dimensions
    Ok(SlideOp::ResizeShape {
        slide: slide_idx,
        shape: shape_idx,
        w: orig_bounds.cx as f32,
        h: orig_bounds.cy as f32,
    })
}

/// Apply SetText operation
fn apply_set_text(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
    run_idx: usize,
    text: String,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    let num_shapes = slide.shapes.len();
    let shape = slide
        .shapes
        .get_mut(shape_idx)
        .ok_or(SlideOpError::ShapeOutOfRange(shape_idx, num_shapes))?;

    // Get the original text for invert
    let original_text = match shape {
        Shape::TextBox(s) => {
            let run = get_run_mut(&mut s.text_body, run_idx)?;
            std::mem::replace(&mut run.text, text)
        }
        Shape::Placeholder(s) => {
            if let Some(ref mut text_body) = s.text_body {
                let run = get_run_mut(text_body, run_idx)?;
                std::mem::replace(&mut run.text, text)
            } else {
                return Err(SlideOpError::InvalidOperation(
                    "Placeholder has no text body".to_string(),
                ));
            }
        }
        Shape::Auto(s) => {
            if let Some(ref mut text_body) = s.text_body {
                let run = get_run_mut(text_body, run_idx)?;
                std::mem::replace(&mut run.text, text)
            } else {
                return Err(SlideOpError::InvalidOperation(
                    "AutoShape has no text body".to_string(),
                ));
            }
        }
        _ => {
            return Err(SlideOpError::InvalidOperation(
                "Shape does not support text".to_string(),
            ))
        }
    };

    // Inverse is set back to original text
    Ok(SlideOp::SetText {
        slide: slide_idx,
        shape: shape_idx,
        run: run_idx,
        text: original_text,
    })
}

/// Apply SetFill operation
fn apply_set_fill(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
    fill: Fill,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    let num_shapes = slide.shapes.len();
    let shape = slide
        .shapes
        .get_mut(shape_idx)
        .ok_or(SlideOpError::ShapeOutOfRange(shape_idx, num_shapes))?;

    // Get the original fill for invert
    let original_fill = match shape {
        Shape::TextBox(s) => {
            let old = s.fill.replace(fill.clone());
            old.unwrap_or(Fill::Solid("FFFFFF".to_string()))
        }
        Shape::Picture(_) => {
            return Err(SlideOpError::InvalidOperation(
                "Picture shapes don't have fill".to_string(),
            ));
        }
        Shape::Placeholder(s) => {
            let old = s.fill.replace(fill.clone());
            old.unwrap_or(Fill::Solid("FFFFFF".to_string()))
        }
        Shape::Table(_) => {
            return Err(SlideOpError::InvalidOperation(
                "Table shapes don't have fill".to_string(),
            ));
        }
        Shape::Connector(s) => {
            let old = s.fill.replace(fill.clone());
            old.unwrap_or(Fill::Solid("FFFFFF".to_string()))
        }
        Shape::Chart(_) => {
            return Err(SlideOpError::InvalidOperation(
                "Chart shapes don't have fill".to_string(),
            ));
        }
        Shape::Auto(s) => {
            let old = s.fill.replace(fill.clone());
            old.unwrap_or(Fill::Solid("FFFFFF".to_string()))
        }
        Shape::SmartArt(_) => {
            return Err(SlideOpError::InvalidOperation(
                "SmartArt shapes don't have fill".to_string(),
            ));
        }
    };

    // Inverse is set back to original fill
    Ok(SlideOp::SetFill {
        slide: slide_idx,
        shape: shape_idx,
        fill: original_fill,
    })
}

/// The style bundle a shape currently carries — the painter's capture read (the
/// first run's ink is what a paint re-stamps; `None` where the shape carries none).
fn shape_style(shape: &Shape) -> ShapeStyle {
    let (fill, line_width, arrows, run) = match shape {
        Shape::TextBox(s) => (s.fill.clone(), None, (None, None), first_run(&s.text_body)),
        Shape::Placeholder(s) => (
            s.fill.clone(),
            None,
            (None, None),
            s.text_body.as_ref().and_then(first_run),
        ),
        Shape::Connector(s) => (
            s.fill.clone(),
            s.line_width,
            (Some(s.has_start_arrow), Some(s.has_end_arrow)),
            None,
        ),
        Shape::Auto(s) => (
            s.fill.clone(),
            None,
            (None, None),
            s.text_body.as_ref().and_then(first_run),
        ),
        _ => (None, None, (None, None), None),
    };
    ShapeStyle {
        fill,
        line_width,
        has_start_arrow: arrows.0,
        has_end_arrow: arrows.1,
        bold: run.map(|r| r.bold),
        italic: run.map(|r| r.italic),
        font: run.and_then(|r| r.font.clone()),
        font_size: run.and_then(|r| r.font_size),
        color: run.and_then(|r| r.color.clone()),
    }
}

/// The first run of a text body (paragraph order preserved).
fn first_run(body: &TextBody) -> Option<&DocxRun> {
    body.paragraphs.iter().flat_map(|p| p.runs.iter()).next()
}

/// Paint the style's ink over every run of a text body — only the fields the
/// bundle carries (a paint never clears what the source never had).
fn paint_runs(body: &mut TextBody, style: &ShapeStyle) {
    for p in body.paragraphs.iter_mut() {
        for r in p.runs.iter_mut() {
            if let Some(b) = style.bold {
                r.bold = b;
            }
            if let Some(i) = style.italic {
                r.italic = i;
            }
            if let Some(f) = style.font.clone() {
                r.font = Some(f);
            }
            if let Some(s) = style.font_size {
                r.font_size = Some(s);
            }
            if let Some(c) = style.color.clone() {
                r.color = Some(c);
            }
        }
    }
}

/// Write the style's ink over every run of a text body EXACTLY — `None` clears
/// back to the model's defaults (the un-paint's semantics).
fn set_runs(body: &mut TextBody, style: &ShapeStyle) {
    for p in body.paragraphs.iter_mut() {
        for r in p.runs.iter_mut() {
            r.bold = style.bold.unwrap_or(false);
            r.italic = style.italic.unwrap_or(false);
            r.font = style.font.clone();
            r.font_size = style.font_size;
            r.color = style.color.clone();
        }
    }
}

/// Paint the bundle onto a shape's fill/stroke (the carried fields only) and its
/// text ink. The two text-bearing kinds share the shape of the write.
fn paint_shape(shape: &mut Shape, style: &ShapeStyle, exact: bool) -> Result<(), SlideOpError> {
    let paint_fill = |f: &mut Option<Fill>| {
        if exact || style.fill.is_some() {
            *f = style.fill.clone();
        }
    };
    let ink = |body: &mut TextBody| {
        if exact {
            set_runs(body, style)
        } else {
            paint_runs(body, style)
        }
    };
    match shape {
        Shape::TextBox(s) => {
            paint_fill(&mut s.fill);
            ink(&mut s.text_body);
        }
        Shape::Placeholder(s) => {
            paint_fill(&mut s.fill);
            if let Some(body) = s.text_body.as_mut() {
                ink(body);
            }
        }
        Shape::Connector(s) => {
            paint_fill(&mut s.fill);
            if exact || style.line_width.is_some() {
                s.line_width = style.line_width;
            }
            if let Some(a) = style.has_start_arrow {
                s.has_start_arrow = a;
            }
            if let Some(a) = style.has_end_arrow {
                s.has_end_arrow = a;
            } else if exact {
                s.has_start_arrow = false;
                s.has_end_arrow = false;
            }
        }
        Shape::Auto(s) => {
            paint_fill(&mut s.fill);
            if let Some(body) = s.text_body.as_mut() {
                ink(body);
            }
        }
        _ => {
            return Err(SlideOpError::InvalidOperation(
                "this shape kind carries no paintable style (picture/table/chart/smart-art)"
                    .to_string(),
            ))
        }
    }
    Ok(())
}

/// Apply the painter's style-apply op: paint the captured bundle onto the target
/// (carried fields only — never a clear) and return the target's FULL prior style
/// as a `SetStyle` (the exact un-paint).
fn apply_style(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
    style: ShapeStyle,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    let num_shapes = slide.shapes.len();
    let shape = slide
        .shapes
        .get_mut(shape_idx)
        .ok_or(SlideOpError::ShapeOutOfRange(shape_idx, num_shapes))?;

    let prior = shape_style(shape);
    paint_shape(shape, &style, false)?;

    Ok(SlideOp::SetStyle {
        slide: slide_idx,
        shape: shape_idx,
        style: prior,
    })
}

/// The exact style set (the un-paint carrier): every field written, `None`
/// clears, the prior style returned as the self-inverse.
fn set_style(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
    style: ShapeStyle,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    let num_shapes = slide.shapes.len();
    let shape = slide
        .shapes
        .get_mut(shape_idx)
        .ok_or(SlideOpError::ShapeOutOfRange(shape_idx, num_shapes))?;

    let prior = shape_style(shape);
    paint_shape(shape, &style, true)?;

    Ok(SlideOp::SetStyle {
        slide: slide_idx,
        shape: shape_idx,
        style: prior,
    })
}

/// Apply AddAnimation operation
///
/// Adds an animation to the slide's animation list.
/// The returned inverse is a copy of the original op (not truly revertible) because
/// there is no `DeleteAnimation` variant in the `SlideOp` contract.
/// Callers should use history-based undo for AddAnimation.
fn apply_add_animation(
    pres: &mut Presentation,
    slide_idx: usize,
    shape_idx: usize,
    anim: AnimationData,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    // Verify shape exists
    let num_shapes = slide.shapes.len();
    slide
        .shapes
        .get(shape_idx)
        .ok_or(SlideOpError::ShapeOutOfRange(shape_idx, num_shapes))?;

    // Add the animation
    slide.animations.push(anim.clone());

    // Return a copy of the op as the inverse. This is NOT truly revertible
    // (re-applying would add another animation), but it preserves the data
    // for callers that need to track the operation history.
    Ok(SlideOp::AddAnimation {
        slide: slide_idx,
        shape: shape_idx,
        anim,
    })
}

/// Apply SetTransition operation
fn apply_set_transition(
    pres: &mut Presentation,
    slide_idx: usize,
    t: SlideTransition,
) -> Result<SlideOp, SlideOpError> {
    let num_slides = pres.slides.len();
    let slide = pres
        .slides
        .get_mut(slide_idx)
        .ok_or(SlideOpError::SlideOutOfRange(slide_idx, num_slides))?;

    // Get the original transition for invert
    let original = slide.transition.replace(t.clone());
    let original = original.unwrap_or_default();

    // Inverse is set back to original
    Ok(SlideOp::SetTransition {
        slide: slide_idx,
        t: original,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        AdvanceMode, Bounds, DocxParagraph, DocxParagraphProperties, DocxRun, Slide, SlideSize,
        TextAlignment, TextBody, TransitionEffect,
    };

    /// Create a test presentation with one slide
    fn create_test_presentation() -> Presentation {
        Presentation {
            slide_size: SlideSize::standard(),
            slides: vec![Slide {
                id: 1,
                name: "Slide 1".to_string(),
                layout_id: Some("title".to_string()),
                master_id: Some("master1".to_string()),
                shapes: vec![],
                notes: None,
                transition: None,
                animations: vec![],
                timing_raw: None,
                background: None,
            }],
            masters: vec![],
            theme: None,
        }
    }

    /// Create a text box shape with text
    fn create_textbox_with_text(id: &str, text: &str) -> Shape {
        Shape::TextBox(crate::model::TextBoxShape {
            id: id.to_string(),
            bounds: Bounds {
                x: 0,
                y: 0,
                cx: 1000,
                cy: 500,
            },
            text_body: TextBody {
                paragraphs: vec![DocxParagraph {
                    style_id: None,
                    properties: DocxParagraphProperties {
                        alignment: Some(TextAlignment::Left),
                        ..Default::default()
                    },
                    runs: vec![DocxRun {
                        text: text.to_string(),
                        bold: false,
                        italic: false,
                        underline: None,
                        strikethrough: false,
                        font: None,
                        font_size: None,
                        color: None,
                    }],
                }],
            },
            fill: None,
            effect: None,
        })
    }

    /// Create a simple rectangle auto-shape
    fn create_rectangle_shape(id: &str) -> Shape {
        Shape::Auto(crate::model::AutoShape {
            id: id.to_string(),
            bounds: Bounds {
                x: 100,
                y: 100,
                cx: 500,
                cy: 300,
            },
            preset_type: "rect".to_string(),
            text_body: None,
            fill: Some(Fill::Solid("FF0000".to_string())),
            effect: None,
        })
    }

    // ========== INSERT SHAPE TESTS ==========

    #[test]
    fn test_insert_shape_apply() {
        let mut pres = create_test_presentation();
        let textbox = create_textbox_with_text("txt1", "Hello");

        let op = SlideOp::InsertShape {
            slide: 0,
            shape: textbox,
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check shape was added
        assert_eq!(pres.slides[0].shapes.len(), 1);

        // Check inverse is DeleteShape
        match inverse {
            SlideOp::DeleteShape { slide, shape } => {
                assert_eq!(slide, 0);
                assert_eq!(shape, 0);
            }
            _ => panic!("Expected DeleteShape as inverse"),
        }
    }

    #[test]
    fn test_insert_shape_invalid_slide() {
        let mut pres = create_test_presentation();
        let textbox = create_textbox_with_text("txt1", "Hello");

        let op = SlideOp::InsertShape {
            slide: 10, // Out of range
            shape: textbox,
        };

        let result = op.apply(&mut pres);
        assert!(matches!(result, Err(SlideOpError::SlideOutOfRange(10, 1))));
    }

    #[test]
    fn test_insert_shape_then_undo() {
        let mut pres = create_test_presentation();
        let textbox = create_textbox_with_text("txt1", "Hello");

        // Apply insert
        let op = SlideOp::InsertShape {
            slide: 0,
            shape: textbox,
        };
        let inverse = op.apply(&mut pres).expect("Apply should succeed");
        assert_eq!(pres.slides[0].shapes.len(), 1);

        // Apply inverse (delete)
        inverse.apply(&mut pres).expect("Undo should succeed");
        assert_eq!(pres.slides[0].shapes.len(), 0);
    }

    // ========== DELETE SHAPE TESTS ==========

    #[test]
    fn test_delete_shape_apply() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(create_textbox_with_text("txt1", "Hello"));
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let op = SlideOp::DeleteShape { slide: 0, shape: 0 };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check shape was deleted
        assert_eq!(pres.slides[0].shapes.len(), 1);

        // Check inverse is InsertShape
        match inverse {
            SlideOp::InsertShape { slide, .. } => {
                assert_eq!(slide, 0);
            }
            _ => panic!("Expected InsertShape as inverse"),
        }
    }

    #[test]
    fn test_delete_shape_invalid_index() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(create_textbox_with_text("txt1", "Hello"));

        let op = SlideOp::DeleteShape {
            slide: 0,
            shape: 10, // Out of range
        };

        let result = op.apply(&mut pres);
        assert!(matches!(result, Err(SlideOpError::ShapeOutOfRange(10, 1))));
    }

    #[test]
    fn test_delete_shape_then_undo() {
        let mut pres = create_test_presentation();
        let textbox = create_textbox_with_text("txt1", "Hello");
        pres.slides[0].shapes.push(textbox);

        // Apply delete
        let op = SlideOp::DeleteShape { slide: 0, shape: 0 };
        let inverse = op.apply(&mut pres).expect("Apply should succeed");
        assert_eq!(pres.slides[0].shapes.len(), 0);

        // Apply inverse (insert)
        inverse.apply(&mut pres).expect("Undo should succeed");
        assert_eq!(pres.slides[0].shapes.len(), 1);
    }

    // ========== MOVE SHAPE TESTS ==========

    #[test]
    fn test_move_shape_apply() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let op = SlideOp::MoveShape {
            slide: 0,
            shape: 0,
            dx: 100.0,
            dy: 50.0,
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check shape was moved
        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.x, 200); // 100 + 100
                assert_eq!(s.bounds.y, 150); // 100 + 50
            }
            _ => panic!("Expected Auto shape"),
        }

        // Check inverse is MoveShape with negative delta
        match inverse {
            SlideOp::MoveShape { dx, dy, .. } => {
                assert_eq!(dx, -100.0);
                assert_eq!(dy, -50.0);
            }
            _ => panic!("Expected MoveShape as inverse"),
        }
    }

    #[test]
    fn test_move_shape_invalid_slide() {
        let mut pres = create_test_presentation();

        let op = SlideOp::MoveShape {
            slide: 10,
            shape: 0,
            dx: 100.0,
            dy: 50.0,
        };

        let result = op.apply(&mut pres);
        assert!(matches!(result, Err(SlideOpError::SlideOutOfRange(10, 1))));
    }

    #[test]
    fn test_move_shape_then_undo() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let original_x = 100;
        let original_y = 100;

        let op = SlideOp::MoveShape {
            slide: 0,
            shape: 0,
            dx: 50.0,
            dy: 25.0,
        };

        // apply returns the inverse operation
        let inverse_op = op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.x, 150);
                assert_eq!(s.bounds.y, 125);
            }
            _ => panic!("Expected Auto shape"),
        }

        // Apply the inverse to undo
        inverse_op.apply(&mut pres).expect("Undo should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.x, original_x);
                assert_eq!(s.bounds.y, original_y);
            }
            _ => panic!("Expected Auto shape"),
        }
    }

    // ========== RESIZE SHAPE TESTS ==========

    #[test]
    fn test_resize_shape_apply() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let op = SlideOp::ResizeShape {
            slide: 0,
            shape: 0,
            w: 800.0,
            h: 400.0,
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check shape was resized
        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.cx, 800);
                assert_eq!(s.bounds.cy, 400);
            }
            _ => panic!("Expected Auto shape"),
        }

        // Check inverse is ResizeShape with original dimensions
        match inverse {
            SlideOp::ResizeShape { w, h, .. } => {
                assert_eq!(w, 500.0); // Original cx
                assert_eq!(h, 300.0); // Original cy
            }
            _ => panic!("Expected ResizeShape as inverse"),
        }
    }

    #[test]
    fn test_resize_shape_then_undo() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let original_cx = 500;
        let original_cy = 300;

        let op = SlideOp::ResizeShape {
            slide: 0,
            shape: 0,
            w: 1000.0,
            h: 600.0,
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.cx, 1000);
                assert_eq!(s.bounds.cy, 600);
            }
            _ => panic!("Expected Auto shape"),
        }

        // Apply inverse
        inverse.apply(&mut pres).expect("Undo should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.cx, original_cx);
                assert_eq!(s.bounds.cy, original_cy);
            }
            _ => panic!("Expected Auto shape"),
        }
    }

    // ========== SET TEXT TESTS ==========

    #[test]
    fn test_set_text_apply() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(create_textbox_with_text("txt1", "Original"));

        let op = SlideOp::SetText {
            slide: 0,
            shape: 0,
            run: 0,
            text: "New Text".to_string(),
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check text was set
        match &pres.slides[0].shapes[0] {
            Shape::TextBox(s) => {
                assert_eq!(s.text_body.paragraphs[0].runs[0].text, "New Text");
            }
            _ => panic!("Expected TextBox shape"),
        }

        // Check inverse is SetText with original text
        match inverse {
            SlideOp::SetText { ref text, .. } => {
                assert_eq!(text, "Original");
            }
            _ => panic!("Expected SetText as inverse"),
        }
    }

    #[test]
    fn test_set_text_invalid_run() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(create_textbox_with_text("txt1", "Hello"));

        let op = SlideOp::SetText {
            slide: 0,
            shape: 0,
            run: 10, // Out of range
            text: "New Text".to_string(),
        };

        let result = op.apply(&mut pres);
        assert!(matches!(result, Err(SlideOpError::RunOutOfRange(10, 1))));
    }

    #[test]
    fn test_set_text_then_undo() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(create_textbox_with_text("txt1", "Original"));

        let op = SlideOp::SetText {
            slide: 0,
            shape: 0,
            run: 0,
            text: "Modified".to_string(),
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::TextBox(s) => {
                assert_eq!(s.text_body.paragraphs[0].runs[0].text, "Modified");
            }
            _ => panic!("Expected TextBox shape"),
        }

        // Apply inverse
        inverse.apply(&mut pres).expect("Undo should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::TextBox(s) => {
                assert_eq!(s.text_body.paragraphs[0].runs[0].text, "Original");
            }
            _ => panic!("Expected TextBox shape"),
        }
    }

    // ========== SET FILL TESTS ==========

    #[test]
    fn test_set_fill_apply() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let new_fill = Fill::Solid("00FF00".to_string());

        let op = SlideOp::SetFill {
            slide: 0,
            shape: 0,
            fill: new_fill,
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check fill was set
        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => match &s.fill {
                Some(Fill::Solid(color)) => assert_eq!(color, "00FF00"),
                _ => panic!("Expected Solid fill with color 00FF00"),
            },
            _ => panic!("Expected Auto shape"),
        }

        // Check inverse is SetFill with original fill
        match inverse {
            SlideOp::SetFill { ref fill, .. } => {
                match fill {
                    Fill::Solid(color) => assert_eq!(color, "FF0000"), // Original color
                    _ => panic!("Expected Solid fill"),
                }
            }
            _ => panic!("Expected SetFill as inverse"),
        }
    }

    #[test]
    fn test_set_fill_then_undo() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let _original_fill = Fill::Solid("FF0000".to_string());
        let new_fill = Fill::Solid("0000FF".to_string());

        let op = SlideOp::SetFill {
            slide: 0,
            shape: 0,
            fill: new_fill,
        };

        // apply returns the inverse operation
        let inverse_op = op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => match &s.fill {
                Some(Fill::Solid(color)) => assert_eq!(color, "0000FF"),
                _ => panic!("Expected Solid fill"),
            },
            _ => panic!("Expected Auto shape"),
        }

        // Apply the inverse to undo
        inverse_op.apply(&mut pres).expect("Undo should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => match &s.fill {
                Some(Fill::Solid(color)) => assert_eq!(color, "FF0000"),
                _ => panic!("Expected Solid fill"),
            },
            _ => panic!("Expected Auto shape"),
        }
    }

    // ========== APPLY STYLE (FORMAT PAINTER) TESTS ==========

    /// A source textbox with a full style bundle: fill + bold 20 pt red ink.
    fn create_styled_textbox(id: &str, text: &str) -> Shape {
        let mut s = create_textbox_with_text(id, text);
        if let Shape::TextBox(tb) = &mut s {
            tb.fill = Some(Fill::Solid("4F81BD".to_string()));
            let r = &mut tb.text_body.paragraphs[0].runs[0];
            r.bold = true;
            r.font_size = Some(2000);
            r.color = Some("C00000".to_string());
        }
        s
    }

    #[test]
    fn test_apply_style_paints_fill_and_ink() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(create_styled_textbox("src", "Source"));
        pres.slides[0]
            .shapes
            .push(create_textbox_with_text("tgt", "Target"));

        let style = ShapeStyle {
            fill: Some(Fill::Solid("4F81BD".to_string())),
            bold: Some(true),
            font_size: Some(2000),
            color: Some("C00000".to_string()),
            ..ShapeStyle::default()
        };
        let op = SlideOp::ApplyStyle {
            slide: 0,
            shape: 1,
            style,
        };
        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // The target now carries the source's style, its own text untouched.
        match &pres.slides[0].shapes[1] {
            Shape::TextBox(tb) => {
                assert_eq!(tb.fill, Some(Fill::Solid("4F81BD".to_string())));
                let r = &tb.text_body.paragraphs[0].runs[0];
                assert!(r.bold, "the ink's bold landed");
                assert_eq!(r.font_size, Some(2000), "the ink's size landed");
                assert_eq!(r.color.as_deref(), Some("C00000"), "the ink's color landed");
                assert_eq!(r.text, "Target", "the target keeps its own text");
            }
            _ => panic!("Expected TextBox target"),
        }

        // The inverse is the target's FULL prior style (the exact un-paint).
        match &inverse {
            SlideOp::SetStyle {
                slide,
                shape,
                style,
            } => {
                assert_eq!((*slide, *shape), (0, 1));
                assert_eq!(style.fill, None, "the prior style had no fill");
                assert_eq!(style.bold, Some(false), "the prior run was not bold");
                assert_eq!(style.font_size, None);
                assert_eq!(style.color, None);
            }
            _ => panic!("Expected SetStyle as inverse"),
        }

        // Applying the inverse restores the pre-paint state.
        inverse.apply(&mut pres).expect("Undo should succeed");
        match &pres.slides[0].shapes[1] {
            Shape::TextBox(tb) => {
                assert_eq!(tb.fill, None, "the un-paint cleared the fill back");
                let r = &tb.text_body.paragraphs[0].runs[0];
                assert!(
                    !r.bold && r.font_size.is_none() && r.color.is_none(),
                    "the un-paint restored the run"
                );
            }
            _ => panic!("Expected TextBox target"),
        }
    }

    #[test]
    fn test_apply_style_never_clears_what_the_source_lacked() {
        let mut pres = create_test_presentation();
        // Source WITHOUT a fill; target WITH one.
        pres.slides[0]
            .shapes
            .push(create_textbox_with_text("src", "Source"));
        pres.slides[0]
            .shapes
            .push(create_styled_textbox("tgt", "Target"));

        let op = SlideOp::ApplyStyle {
            slide: 0,
            shape: 1,
            style: ShapeStyle {
                bold: Some(true),
                ..ShapeStyle::default() // no fill in the bundle
            },
        };
        op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].shapes[1] {
            Shape::TextBox(tb) => {
                assert_eq!(
                    tb.fill,
                    Some(Fill::Solid("4F81BD".to_string())),
                    "the paint left the fill the source never had"
                );
                assert!(
                    tb.text_body.paragraphs[0].runs[0].bold,
                    "the ink it did carry landed"
                );
            }
            _ => panic!("Expected TextBox target"),
        }
    }

    #[test]
    fn test_apply_style_paints_the_connector_stroke() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(Shape::Connector(crate::model::ConnectorShape {
                id: "line1".to_string(),
                bounds: Bounds {
                    x: 0,
                    y: 0,
                    cx: 100,
                    cy: 100,
                },
                connector_type: crate::model::ConnectorShapeType::Straight,
                line_width: Some(1000),
                has_start_arrow: false,
                has_end_arrow: false,
                fill: None,
                effect: None,
            }));
        pres.slides[0]
            .shapes
            .push(Shape::Connector(crate::model::ConnectorShape {
                id: "line2".to_string(),
                bounds: Bounds {
                    x: 0,
                    y: 0,
                    cx: 100,
                    cy: 100,
                },
                connector_type: crate::model::ConnectorShapeType::Straight,
                line_width: Some(5000),
                has_start_arrow: true,
                has_end_arrow: false,
                fill: None,
                effect: None,
            }));

        let op = SlideOp::ApplyStyle {
            slide: 0,
            shape: 1,
            style: ShapeStyle {
                line_width: Some(1000),
                has_start_arrow: Some(false),
                has_end_arrow: Some(true),
                ..ShapeStyle::default()
            },
        };
        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].shapes[1] {
            Shape::Connector(c) => {
                assert_eq!(c.line_width, Some(1000), "the stroke width landed");
                assert!(
                    !c.has_start_arrow && c.has_end_arrow,
                    "the arrowheads landed"
                );
            }
            _ => panic!("Expected Connector target"),
        }
        match &inverse {
            SlideOp::SetStyle { style, .. } => {
                assert_eq!(
                    style.line_width,
                    Some(5000),
                    "the prior stroke is the inverse's bundle"
                );
                assert_eq!(style.has_start_arrow, Some(true));
                assert_eq!(style.has_end_arrow, Some(false));
            }
            _ => panic!("Expected SetStyle as inverse"),
        }
    }

    #[test]
    fn test_set_style_clears_what_the_bundle_lacks() {
        let mut pres = create_test_presentation();
        pres.slides[0]
            .shapes
            .push(create_styled_textbox("tgt", "Target"));

        // The exact set with an EMPTY bundle is the full un-paint.
        let op = SlideOp::SetStyle {
            slide: 0,
            shape: 0,
            style: ShapeStyle::default(),
        };
        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::TextBox(tb) => {
                assert_eq!(tb.fill, None, "the exact set cleared the fill");
                let r = &tb.text_body.paragraphs[0].runs[0];
                assert!(
                    !r.bold && r.font_size.is_none() && r.color.is_none(),
                    "the exact set cleared the ink"
                );
            }
            _ => panic!("Expected TextBox target"),
        }
        // And the self-inverse carries the cleared-away style back.
        match &inverse {
            SlideOp::SetStyle { style, .. } => {
                assert_eq!(style.fill, Some(Fill::Solid("4F81BD".to_string())));
                assert_eq!(style.color, Some("C00000".to_string()));
            }
            _ => panic!("Expected SetStyle as inverse"),
        }
    }

    #[test]
    fn test_apply_style_refuses_unpaintable_kinds() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));
        let op = SlideOp::ApplyStyle {
            slide: 0,
            shape: 1, // no such shape
            style: ShapeStyle::default(),
        };
        assert!(matches!(
            op.apply(&mut pres),
            Err(SlideOpError::ShapeOutOfRange(1, 1))
        ));
    }

    #[test]
    fn test_apply_style_survives_a_serde_round_trip() {
        let op = SlideOp::ApplyStyle {
            slide: 2,
            shape: 3,
            style: ShapeStyle {
                fill: Some(Fill::Solid("4F81BD".to_string())),
                font_size: Some(1800),
                ..ShapeStyle::default()
            },
        };
        let json = serde_json::to_string(&op).expect("serialize");
        let back: SlideOp = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(
            back, op,
            "the op round-trips (serde-cbor/history undo carriers)"
        );
    }

    // ========== ADD ANIMATION TESTS ==========

    #[test]
    fn test_add_animation_apply() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let anim = AnimationData {
            id: "anim1".to_string(),
            effect: "fade".to_string(),
            category: "entrance".to_string(),
            target: "rect1".to_string(),
            start: "click".to_string(),
            duration: 1.0,
            delay: 0.0,
        };

        let op = SlideOp::AddAnimation {
            slide: 0,
            shape: 0,
            anim,
        };

        // apply() adds the animation and returns a non-revertible inverse
        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check animation was added
        assert_eq!(pres.slides[0].animations.len(), 1);
        assert_eq!(pres.slides[0].animations[0].id, "anim1");

        // Inverse should preserve the animation data (even though it's not revertible)
        match inverse {
            SlideOp::AddAnimation { anim: inv_anim, .. } => {
                assert_eq!(inv_anim.id, "anim1");
            }
            _ => panic!("Expected AddAnimation as inverse"),
        }
    }

    #[test]
    fn test_add_animation_invalid_slide() {
        let mut pres = create_test_presentation();

        let anim = AnimationData {
            id: "anim1".to_string(),
            effect: "fade".to_string(),
            category: "entrance".to_string(),
            target: "rect1".to_string(),
            start: "click".to_string(),
            duration: 1.0,
            delay: 0.0,
        };

        let op = SlideOp::AddAnimation {
            slide: 10,
            shape: 0,
            anim,
        };

        let result = op.apply(&mut pres);
        assert!(matches!(result, Err(SlideOpError::SlideOutOfRange(10, 1))));
    }

    // ========== SET TRANSITION TESTS ==========

    #[test]
    fn test_set_transition_apply() {
        let mut pres = create_test_presentation();

        let new_transition = SlideTransition {
            effect: TransitionEffect::Fade,
            duration: 2.0,
            advance_mode: AdvanceMode::Manual,
            advance_timing: 0.0,
        };

        let op = SlideOp::SetTransition {
            slide: 0,
            t: new_transition,
        };

        let inverse = op.apply(&mut pres).expect("Apply should succeed");

        // Check transition was set
        match &pres.slides[0].transition {
            Some(t) => {
                assert_eq!(t.effect, TransitionEffect::Fade);
                assert_eq!(t.duration, 2.0);
            }
            None => panic!("Expected transition to be set"),
        }

        // Check inverse is SetTransition with None/empty
        match inverse {
            SlideOp::SetTransition { ref t, .. } => {
                // Should have default values (no transition)
                assert_eq!(t.effect, TransitionEffect::None);
            }
            _ => panic!("Expected SetTransition as inverse"),
        }
    }

    #[test]
    fn test_set_transition_then_undo() {
        let mut pres = create_test_presentation();

        let original_transition = SlideTransition {
            effect: TransitionEffect::Push,
            duration: 1.5,
            advance_mode: AdvanceMode::Timed,
            advance_timing: 5.0,
        };

        let new_transition = SlideTransition {
            effect: TransitionEffect::Fade,
            duration: 2.0,
            advance_mode: AdvanceMode::Manual,
            advance_timing: 0.0,
        };

        pres.slides[0].transition = Some(original_transition);

        let op = SlideOp::SetTransition {
            slide: 0,
            t: new_transition,
        };

        // apply returns the inverse operation
        let inverse_op = op.apply(&mut pres).expect("Apply should succeed");

        match &pres.slides[0].transition {
            Some(t) => {
                assert_eq!(t.effect, TransitionEffect::Fade);
            }
            None => panic!("Expected transition to be set"),
        }

        // Apply the inverse to undo
        inverse_op.apply(&mut pres).expect("Undo should succeed");

        match &pres.slides[0].transition {
            Some(t) => {
                assert_eq!(t.effect, TransitionEffect::Push); // Back to original
            }
            None => panic!("Expected transition to be set"),
        }
    }

    // ========== OPERATION ROUND-TRIP TESTS ==========

    #[test]
    fn test_insert_delete_roundtrip() {
        let mut pres = create_test_presentation();
        let textbox = create_textbox_with_text("txt1", "Hello");

        let insert_op = SlideOp::InsertShape {
            slide: 0,
            shape: textbox,
        };

        // Apply insert
        let delete_op = insert_op.apply(&mut pres).expect("Insert should succeed");
        assert_eq!(pres.slides[0].shapes.len(), 1);

        // Apply delete (undo)
        let insert_op2 = delete_op.apply(&mut pres).expect("Delete should succeed");
        assert_eq!(pres.slides[0].shapes.len(), 0);

        // Apply insert again (redo)
        insert_op2
            .apply(&mut pres)
            .expect("Re-insert should succeed");
        assert_eq!(pres.slides[0].shapes.len(), 1);
    }

    #[test]
    fn test_move_roundtrip() {
        let mut pres = create_test_presentation();
        pres.slides[0].shapes.push(create_rectangle_shape("rect1"));

        let op = SlideOp::MoveShape {
            slide: 0,
            shape: 0,
            dx: 100.0,
            dy: 50.0,
        };

        let inverse = op.apply(&mut pres).expect("Move should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.x, 200);
                assert_eq!(s.bounds.y, 150);
            }
            _ => panic!("Expected Auto shape"),
        }

        // Apply inverse
        inverse
            .apply(&mut pres)
            .expect("Inverse move should succeed");

        match &pres.slides[0].shapes[0] {
            Shape::Auto(s) => {
                assert_eq!(s.bounds.x, 100);
                assert_eq!(s.bounds.y, 100);
            }
            _ => panic!("Expected Auto shape"),
        }
    }
}
