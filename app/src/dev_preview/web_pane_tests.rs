use super::title_of;

#[test]
fn panes_are_called_by_host_and_port() {
    assert_eq!(title_of("http://localhost:4321/"), "localhost:4321");
    assert_eq!(title_of("http://127.0.0.1:5173/docs?x=1"), "127.0.0.1:5173");
    assert_eq!(title_of("https://example.com#top"), "example.com");
    assert_eq!(title_of("localhost:3000"), "localhost:3000");
}
