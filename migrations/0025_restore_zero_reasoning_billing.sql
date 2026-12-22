-- R26 A-140: restore supplier completion counts frozen wrongly by 0023.
UPDATE usage_events
SET billed_completion_tokens = CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END
WHERE count_source = 'gateway'
  AND declared_reasoning_tokens = 0
  AND COALESCE(trusted_reasoning_tokens, 0) = 0
  AND billed_completion_tokens =
      CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0
           ELSE COALESCE(gateway_completion_tokens, 0) END
  AND ABS(
      (CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END) -
      (CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0
            ELSE COALESCE(gateway_completion_tokens, 0) END)
  ) * 100 <=
      (CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0
            ELSE COALESCE(gateway_completion_tokens, 0) END) * 2;
