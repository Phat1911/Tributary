ALTER TABLE usage_events ADD COLUMN count_source TEXT NOT NULL DEFAULT 'supplier';
ALTER TABLE usage_events ADD COLUMN tokenizer_id TEXT NOT NULL DEFAULT 'none';
ALTER TABLE usage_events ADD COLUMN gateway_prompt_tokens BIGINT;
ALTER TABLE usage_events ADD COLUMN gateway_completion_tokens BIGINT;
