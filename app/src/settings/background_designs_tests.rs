use super::*;

fn design(name: &str) -> BackgroundDesign {
    BackgroundDesign {
        name: name.to_string(),
        image: PathBuf::from("image.png"),
        strength: DEFAULT_STRENGTH,
        theme: None,
    }
}

#[test]
fn new_designs_take_the_first_free_number() {
    assert_eq!(next_design_name(&[]), "Design 1");
    assert_eq!(
        next_design_name(&[design("Design 1"), design("Design 3")]),
        "Design 2"
    );
    assert_eq!(
        next_design_name(&[design("Sunset"), design("Design 1")]),
        "Design 2"
    );
}
