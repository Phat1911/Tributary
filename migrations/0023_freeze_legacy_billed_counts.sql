-- R26 A-123: freeze pre-0020 billing without rewriting its stored cost.
UPDATE usage_events SET
    billed_prompt_tokens = CASE WHEN billed_prompt_tokens IS NULL THEN
        CASE WHEN count_source = 'gateway' THEN
            CASE WHEN COALESCE(gateway_prompt_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_prompt_tokens, 0) END
        ELSE
            CASE WHEN prompt_tokens < 0 THEN 0 ELSE prompt_tokens END
        END
    ELSE billed_prompt_tokens END,
    billed_completion_tokens = CASE WHEN billed_completion_tokens IS NULL THEN
        CASE WHEN count_source <> 'gateway' THEN
            CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END
        WHEN COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) > 0
         AND ABS(
            (CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END) -
            ((CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_completion_tokens, 0) END) +
             (CASE WHEN COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) < 0 THEN 0 ELSE COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) END))
         ) * 100 <=
            ((CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_completion_tokens, 0) END) +
             (CASE WHEN COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) < 0 THEN 0 ELSE COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) END)) * 2
        THEN CASE WHEN completion_tokens < 0 THEN 0 ELSE completion_tokens END
        ELSE
            (CASE WHEN COALESCE(gateway_completion_tokens, 0) < 0 THEN 0 ELSE COALESCE(gateway_completion_tokens, 0) END) +
            (CASE WHEN COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) < 0 THEN 0 ELSE COALESCE(trusted_reasoning_tokens, declared_reasoning_tokens, 0) END)
        END
    ELSE billed_completion_tokens END
WHERE billed_prompt_tokens IS NULL OR billed_completion_tokens IS NULL;
