-- R22 A-115: the content-only floor and every-forwarded-text ceiling are distinct.
ALTER TABLE usage_events ADD COLUMN forwarded_prompt_tokens BIGINT;
