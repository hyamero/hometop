CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL);
CREATE TABLE credential (id TEXT PRIMARY KEY, provider TEXT, secret TEXT);
INSERT INTO credential VALUES ('cred_1', 'anthropic', 'fake-secret-never-read');
INSERT INTO credential VALUES ('cred_2', 'openai', 'another-fake-secret');
INSERT INTO message VALUES ('msg_o1', 'ses_old', 1796990000000, 1796990000000,
  '{"role":"user","time":{"created":1796990000000},"summary":{"title":"An older session here"},"agent":"build","model":{"providerID":"anthropic","modelID":"claude-sonnet-4-5"}}');
INSERT INTO message VALUES ('msg_o2', 'ses_old', 1796990001000, 1796990009000,
  '{"role":"assistant","parentID":"msg_o1","mode":"build","agent":"build","path":{"cwd":"/p/hometop","root":"/p/hometop"},"cost":0,"tokens":{"input":10,"output":5,"reasoning":0,"cache":{"read":0,"write":0}},"modelID":"claude-sonnet-4-5","providerID":"anthropic","time":{"created":1796990001000,"completed":1796990009000},"finish":"stop"}');
INSERT INTO message VALUES ('msg_h1', 'ses_hometop', 1796992760000, 1796992760000,
  '{"role":"user","time":{"created":1796992760000},"summary":{"title":"Draw the agents tab"},"agent":"build","model":{"providerID":"anthropic","modelID":"claude-sonnet-4-5"}}');
INSERT INTO message VALUES ('msg_h2', 'ses_hometop', 1796992761000, 1796992790000,
  '{"role":"assistant","parentID":"msg_h1","mode":"build","agent":"build","path":{"cwd":"/p/hometop","root":"/p/hometop"},"cost":0.01,"tokens":{"input":1200,"output":80,"reasoning":10,"cache":{"read":3000,"write":0}},"modelID":"claude-sonnet-4-5","providerID":"anthropic","time":{"created":1796992761000,"completed":1796992790000},"finish":"tool-calls"}');
INSERT INTO message VALUES ('msg_h3', 'ses_hometop', 1796992790100, 1796992800000,
  '{"role":"assistant","parentID":"msg_h1","mode":"build","agent":"build","path":{"cwd":"/p/hometop","root":"/p/hometop"},"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}},"modelID":"claude-sonnet-4-5","providerID":"anthropic","time":{"created":1796992790100}}');
INSERT INTO message VALUES ('msg_a1', 'ses_api', 1796992800000, 1796992800000,
  '{"role":"user","time":{"created":1796992800000},"summary":{"title":"Retire the old routes"},"agent":"build","model":{"providerID":"openai","modelID":"gpt-5"}}');
INSERT INTO message VALUES ('msg_a2', 'ses_api', 1796992801000, 1796992866000,
  '{"role":"assistant","parentID":"msg_a1","mode":"build","agent":"build","path":{"cwd":"/p/api-gateway","root":"/p/api-gateway"},"cost":0.02,"tokens":{"input":5000,"output":120,"reasoning":20,"cache":{"read":4000,"write":0}},"modelID":"gpt-5","providerID":"openai","time":{"created":1796992801000,"completed":1796992866000},"finish":"stop"}');
