ALTER TABLE usage_events ADD COLUMN trusted_reasoning_tokens BIGINT;
ALTER TABLE usage_events ADD COLUMN supplier_model TEXT;
ALTER TABLE usage_events ADD COLUMN recount_flags_json TEXT;
ALTER TABLE usage_events ADD COLUMN billed_prompt_tokens BIGINT;
ALTER TABLE usage_events ADD COLUMN billed_completion_tokens BIGINT;
