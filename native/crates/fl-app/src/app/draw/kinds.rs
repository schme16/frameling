//! The kinds of shape beyond the drawing basics, as the tools know them (`src/particles/kind.ts`, `src/text/kind.ts`): the box each
//! takes up and how it is moved about. An emitter is a box round its centre (`fl-particles`); text is `fl-text`'s: its true box, from the layout.

use fl_doc::shape_kinds::ShapeKinds;

pub fn kinds() -> ShapeKinds {
    let mut k = ShapeKinds::new();
    fl_particles::kind::register(&mut k);
    fl_text::kind::register(&mut k);
    k
}
