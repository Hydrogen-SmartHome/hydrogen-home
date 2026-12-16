import unittest
from unittest.mock import Mock
from bridge import Jellyfin, Audiobookshelf


class MediaTests(unittest.TestCase):
    def test_jellyfin(self):
        hub, request = Mock(), Mock()
        player = Jellyfin(hub, request)
        client = dict(DeviceId="tv", Id="session", DeviceName="TV", SupportsRemoteControl=True,
                      NowPlayingItem={"Name": "Film"}, PlayState={"IsPaused": False})
        request.return_value = [client]
        player.poll()
        uid = hub.set_state.call_args.args[0]
        hub.set_state.assert_called_with(uid, "playing", {"title": "Film", "artist": None})
        cmd = Mock(unique_id=uid, service="pause")
        player.command(cmd)
        request.assert_called_with("/Sessions/session/Playing/Pause", "POST")
        client["PlayState"]["IsPaused"] = True
        player.poll()
        self.assertEqual(hub.set_state.call_args.args[1], "paused")
        request.return_value = []
        player.poll()
        hub.set_state.assert_called_with(uid, "unavailable")
        with self.assertRaises(ValueError):
            player.command(cmd)

    def test_books(self):
        hub, request = Mock(), Mock()
        books = Audiobookshelf(hub, request)
        book = dict(id="b", mediaType="book", progressLastUpdate=2,
                    media={"metadata": {"title": "Dune"}})
        request.side_effect = [{"libraryItems": [dict(book, mediaType="podcast"), book]},
                               {"progress": 0.427}, {"libraryItems": []}]
        books.poll()
        request.assert_called_with("/api/me/progress/b")
        hub.set_state.assert_any_call("book", "Dune")
        hub.set_state.assert_called_with("progress", 42.7)
        books.poll()
        hub.set_state.assert_called_with("progress", "unknown")

    def test_api_headers_and_base_path(self):
        from bridge import api
        from unittest.mock import patch
        with patch.dict("os.environ", JELLYFIN_URL="https://example.org/jellyfin/",
                        JELLYFIN_TOKEN="test"), patch("bridge.build_opener") as opener:
            api("jellyfin")("/Sessions/id/Playing/Pause", "POST")
            req = opener.return_value.open.call_args.args[0]
            self.assertEqual(req.full_url, "https://example.org/jellyfin/Sessions/id/Playing/Pause")
            self.assertEqual(req.get_header("Authorization"), 'MediaBrowser Token="test"')
            self.assertEqual(req.get_method(), "POST")
