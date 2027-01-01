"""Run from the media toolkit root with the toolkit virtual environment."""
from pathlib import Path
import json
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import AsyncMock, patch

from topic_review import ReviewerError, apply_one, digest, recommend, validate


class ReviewTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        tmp=tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root=Path(tmp.name)
        self.entries=[]
        for name in ("source.jpg","copy.jpg"):
            path=self.root/name
            path.write_bytes(b"fixture")
            self.entries.append(dict(name=name,sha256=digest(path),message_id=123,media_id="456"))
        self.keep,self.drop=self.entries
        self.api=SimpleNamespace(MessageEmpty=type(None),get_topic_id=lambda m:1,
                                 _delete_telegram_message_without_confirm=AsyncMock())
        self.msg=SimpleNamespace(id=123,media=SimpleNamespace(document=SimpleNamespace(id=456)))
        self.client=SimpleNamespace(get_messages=AsyncMock(side_effect=[self.msg,None]))

    async def apply(self):
        return await apply_one(self.api,self.client,None,1,self.root,self.root,self.drop,self.keep)

    async def test_missing_local(self):
        (self.root/"copy.jpg").unlink()
        result=await self.apply()
        self.assertEqual((result["local"],result["remote"]),("absent","deleted"))

    async def test_missing_remote(self):
        self.client.get_messages=AsyncMock(return_value=None)
        result=await self.apply()
        self.assertEqual((result["local"],result["remote"]),("deleted","absent"))
        self.api._delete_telegram_message_without_confirm.assert_not_called()

    async def test_changed_media(self):
        self.msg.media.document.id=999
        with self.assertRaises(ValueError):
            await self.apply()
        self.assertTrue((self.root/"copy.jpg").exists())

    async def test_missing_keeper(self):
        (self.root/"source.jpg").unlink()
        with self.assertRaises(ValueError):
            await self.apply()
        self.client.get_messages.assert_not_called()

    def test_sibling_album_link(self):
        from topic_review import linked_albums, Engine
        rows = {"1":dict(grouped_id=1,source_urls=[]),
                "2":dict(grouped_id=1,source_urls=["https://www.instagram.com/p/demo/"]),
                "3":dict(grouped_id=2,source_urls=["https://tiktok.com.invalid/"]),
                "4":dict(grouped_id=None,source_urls=["https://www.tiktok.com/"])}
        self.assertEqual(linked_albums(Engine().main, rows), {1})

    def test_outside_pair(self):
        with self.assertRaises(ValueError):
            validate(dict(verdict="duplicate",remove=["../wrong"],keep="source.jpg",
                          reason="invalid proposal filename"),self.entries)

    def test_reviewer_uses_isolated_config_and_reports_tool_by_name(self):
        def run(args, *, env, **kwargs):
            config = json.loads((Path(env["XDG_CONFIG_HOME"]) / "opencode" / "opencode.json").read_text())
            self.assertEqual(config["mcp"], {"servers": {}})
            self.assertEqual(config["agents"]["media-reviewer"]["permissions"],
                             [{"action": "*", "resource": "*", "effect": "deny"}])
            self.assertIn("media-reviewer", args)
            return SimpleNamespace(returncode=0, stdout=b'{"type":"tool_use","part":{"tool":"read"}}\n')

        with patch("topic_review.subprocess.run", side_effect=run):
            with self.assertRaisesRegex(ReviewerError, "attempted a tool call: read"):
                recommend("Compare previews.", self.entries, [], {})


if __name__=="__main__":
    unittest.main()
