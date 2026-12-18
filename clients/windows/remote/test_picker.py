"""No external services, account data or real task execution."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch
import muse_agent as agent


class Picker(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        for attr, val in (("PROFILE", Path(tmp.name)/"profile.json"), ("OWNER","fixture-owner")):
            p = patch.object(agent, attr, val)
            p.start()
            self.addCleanup(p.stop)

    def test_plan(self):
        with patch.object(agent, "refresh_credential",return_value=Mock(access_token="fixture")), \
             patch.object(agent._login_mod,"_get_json",return_value={"models":[
                 {"visibility":"hide","slug":"skip"},
                 {"visibility":"list","slug":"available","display_name":"Test"}
             ]}) as catalog:
            saved=agent.model_action(dict(action="save",provider="chatgpt"))
            self.assertEqual(catalog.call_args.args[0],"https://api.openai.com/v1/models")
            self.assertEqual(saved,agent.profile())
            env=agent.planner_env(saved)
            self.assertEqual(env["FREEFALL_PROVIDER"],"openai:available")
            self.assertEqual(env["OPENAI_API_KEY"],"fixture")
            self.assertEqual(env["FREEFALL_OPENAI_BASE_URL"],"https://api.openai.com/v1")
            self.assertNotIn("fixture",agent.PROFILE.read_text())

    def test_returning_account_callback(self):
        import time, jwt
        from cryptography.hazmat.primitives.asymmetric import rsa
        login = agent._login_mod
        saved = login.Credential("chatgpt","",client_id="test-issued",host_id="fixture")
        flow = login.ChatGPTLogin.start(saved,agent_name="Nimbus")
        flow._result.update(state=flow.state,code="fixture")
        key = rsa.generate_private_key(public_exponent=65537,key_size=2048)
        claims = {"iss":"https://auth.openai.com","aud":saved.client_id,"exp":time.time()+60,
                  "nonce":flow._nonce,"sub":"sample"}
        tokens = dict(id_token=jwt.encode(claims,key,algorithm="RS256"),
                      access_token="fixture",refresh_token="sample",scope="chatgpt.tokens.use.direct")
        get = Mock(return_value={"models":[{"slug":"test-model","visibility":"list"}]})
        post = Mock(return_value=tokens)
        with patch.object(jwt,"PyJWKClient") as client:
            client.return_value.get_signing_key_from_jwt.return_value.key=key.public_key()
            result = flow.wait(timeout=1,post=post,get=get)
            self.assertEqual(result.client_id,saved.client_id)
            self.assertEqual(result.subject,"sample")
            self.assertEqual(result.model,"test-model")
            self.assertEqual(post.call_args.args[0],"https://auth.openai.com/api/accounts/oauth/token")
            self.assertIn(b"client_id=test-issued", post.call_args.args[1])
            flow._nonce="different"
            with self.assertRaises(login.LoginError):
                flow.wait(timeout=1,post=post,get=get)

    def test_api_key(self):
        keys={}
        with patch.object(agent._providers_mod,"load_key",keys.get), \
             patch.object(agent._providers_mod,"store_key",keys.__setitem__), \
             patch.object(agent._providers_mod,"_get_json",return_value={"data":[
                 {"id":"gpt-realtime"},{"id":"gpt-4.1-mini"},{"id":"text-embedding"}
             ]}) as get:
            saved=agent.model_action(dict(provider="openai",action="save",key="fixture",baseUrl="https://invalid.example"))
            self.assertEqual(get.call_args.args[0],"https://api.openai.com/v1/models")
            self.assertEqual(agent.planner_env(saved)["OPENAI_API_KEY"],"fixture")
            self.assertEqual(saved["model"],"gpt-4.1-mini")
            self.assertNotIn("fixture",agent.PROFILE.read_text())
            self.assertNotIn("OPENAI_API_KEY",agent.planner_env(agent.DEFAULT))

    def test_owner_decision(self):
        handler=Mock()
        handler.headers={}
        handler.host_ok.return_value=True
        handler.route="/muse/pairing-request"
        handler.body.return_value={"id":"fixture","source":"relay"}
        with patch.object(agent,"state",{"pending":None,"approved":True}):
            agent.H.do_POST(handler)
            self.assertFalse(agent.state["approved"])
            handler.route="/muse/pairing-decision"
            handler.body.return_value={"id":"fixture","owner":"wrong","approve":True}
            agent.H.do_POST(handler)
            self.assertEqual(handler.send_json.call_args.args[-1],403)
            handler.body.return_value["owner"]="fixture-owner"
            agent.H.do_POST(handler)
            self.assertTrue(agent.state["approved"])
            self.assertIsNone(agent.state["pending"])
            self.assertEqual(agent.state["decision_id"],"fixture")
            agent.H.do_POST(handler)
            self.assertEqual(handler.send_json.call_args.args[-1],409)

    def test_large_credential(self):
        values={}
        with patch.object(agent._providers_mod,"load_key",values.get), \
             patch.object(agent._providers_mod,"store_key",values.__setitem__), \
             patch.object(agent._providers_mod,"delete_key",values.pop):
            for count in (6000,3600):
                cred=agent._login_mod.Credential("chatgpt","a"*count)
                agent._cred_store("chatgpt",cred)
                self.assertEqual(agent._cred_load("chatgpt"),cred)
                self.assertTrue(all(len(v.encode("utf-16-le"))<=2560 for v in values.values()))


if __name__=="__main__":
    unittest.main()
