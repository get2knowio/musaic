//! The editions browse request and the release front address (spec 013). The
//! resolver's own browse stays as recorded: its query is a replay key.

use musaic_net::preview::check_public_url;
use musaic_net::release_front_url;
use musaic_net::{MusicBrainzClient, ReplayTransport};

type Mb = MusicBrainzClient<ReplayTransport>;

const GROUP: &str = "aaaaaaaa-0000-4000-8000-000000000001";

#[test]
fn the_editions_request_pages_and_asks_for_labels() {
    let r = Mb::editions_request(GROUP, 100);
    assert_eq!(
        r.url(),
        format!(
            "https://musicbrainz.org/ws/2/release?release-group={GROUP}&fmt=json\
             &inc=media%2Brecordings%2Bartist-credits%2Blabels&limit=100&offset=100"
        )
    );
    assert_ne!(r.replay_key(), Mb::editions_request(GROUP, 0).replay_key());
}

#[test]
fn the_resolvers_browse_is_unchanged() {
    assert_eq!(
        Mb::browse_request(GROUP).url(),
        format!(
            "https://musicbrainz.org/ws/2/release?release-group={GROUP}&fmt=json\
             &inc=media%2Brecordings%2Bartist-credits&limit=25"
        )
    );
}

#[test]
fn the_release_front_is_a_public_thumbnail() {
    let url = release_front_url(GROUP);
    assert_eq!(
        url,
        format!("https://coverartarchive.org/release/{GROUP}/front-500")
    );
    assert!(check_public_url(&url).is_ok());
}
