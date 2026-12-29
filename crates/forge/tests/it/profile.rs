//! Someone's public profile (#272), on the three forges' fakes.

use texcraft_forge::profile;

use crate::{block_on, papers};

#[test]
fn a_profile_gives_the_name_and_the_picture_without_a_token() {
    for fake in papers() {
        let at = fake.address();
        let url = format!("{}/uploads/bob.png", at.instance);
        fake.set_profile("bob", "Bob Lee", &url, b"a picture");
        let t = fake.transport();
        let found = block_on(profile::find(&*t, &at.instance, at.service, None, "bob")).unwrap().expect("no profile");
        assert_eq!(found.name.as_deref(), Some("Bob Lee"));
        let bytes = block_on(profile::picture(&*t, at.service, &found.picture.expect("no picture"))).unwrap();
        assert_eq!(bytes, b"a picture");
    }
}

/// A forge names Gravatar for those who uploaded no picture: nothing is asked of it, nor of a
/// host made to look like the forge.
#[test]
fn a_picture_kept_elsewhere_is_left_out() {
    for fake in papers() {
        let at = fake.address();
        let host = at.instance.trim_start_matches("https://");
        let elsewhere = [
            "https://secure.gravatar.com/avatar/abc?s=80".to_owned(),
            format!("https://{host}.evil.example/a.png"),
            format!("https://evil{host}/a.png"),
            format!("https://{host}@evil.example/a.png"),
            format!("http://{host}/a.png"),
            "//evil.example/a.png".to_owned(),
        ];
        for url in elsewhere {
            fake.set_profile("bob", "Bob Lee", &url, b"a picture");
            let found = block_on(profile::find(&*fake.transport(), &at.instance, at.service, None, "bob")).unwrap().expect("no profile");
            assert_eq!(found.picture, None, "{url} is not on {host}");
        }
    }
}
