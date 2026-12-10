use super::ResizableState;

#[test]
fn transient_tight_bounds_do_not_clobber_preferred_size() {
    let mut state = ResizableState::new(340.0);
    state.bounds = Some((180.0, 600.0));
    assert_eq!(state.clamped_size(), 340.0);

    // Simulates a transient narrow/minimized window layout frame.
    state.bounds = Some((180.0, 220.0));
    assert_eq!(state.clamped_size(), 220.0);
    assert_eq!(state.size(), 340.0);

    // Once the window returns to normal width, the preferred width is restored.
    state.bounds = Some((180.0, 600.0));
    assert_eq!(state.clamped_size(), 340.0);
}
