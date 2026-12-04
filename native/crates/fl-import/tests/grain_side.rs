//! How much of a brush file's paper picture is kept (`set_file_texture_side`): the setting in Preferences > Performance. Its own test file,
//! so the global it sets cannot reach another test.

use fl_import::brushes::procreate::{file_texture_side, picture_from_pixels, set_file_texture_side};

#[test]
fn the_importer_keeps_a_paper_picture_at_the_size_set_and_the_usual_for_anything_else() {
    // A photographed paper, 1800 across, with some grain in it.
    let (w, h) = (1800usize, 1800usize);
    let rgba: Vec<u8> = (0..w * h).flat_map(|i| { let v = (i.wrapping_mul(2654435761) >> 7) as u8; [v, v, v, 255] }).collect();
    assert_eq!(file_texture_side(), 1024, "1024 until it is set");
    for (set, want) in [(512, 512), (1024, 1024), (2048, 1024), (0, 1024), (256, 1024)] {
        set_file_texture_side(set);
        assert_eq!(file_texture_side(), want, "set {set}");
        let pic = picture_from_pixels(w, h, &rgba, file_texture_side()).expect("a picture");
        assert_eq!(pic["side"].as_u64(), Some(want as u64), "set {set}");
    }
}
