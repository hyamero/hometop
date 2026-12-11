CREATE TABLE message (id text, session_id text, time_created integer, time_updated integer, data text);
CREATE TABLE credential (id text, secret text);
INSERT INTO credential VALUES ('c1', 'never-read');
INSERT INTO message VALUES ('m1', 's1', 1, 1796600000000, '{"role":"assistant","modelID":"gpt-5.3-codex","tokens":{"input":100,"output":10,"reasoning":2,"cache":{"read":50,"write":5}},"time":{"created":1796600000000,"completed":1796600001000}}');
INSERT INTO message VALUES ('m2', 's1', 2, 1796600002000, '{"role":"assistant","modelID":"gpt-5.3-codex","tokens":{"input":7},"time":{"created":1796600002000,"completed":0}}');
INSERT INTO message VALUES ('m3', 's1', 3, 1796600003000, '{"role":"user","tokens":{"input":1},"time":{"created":1796600003000,"completed":1796600003000}}');
