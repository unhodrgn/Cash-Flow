-- One line per entry, currency and row of the cash-flow table; money in is above 0.
CREATE VIEW cash_flow_lines WITH (security_invoker = true) AS
SELECT l.entry_id, l.occurred_on, l.currency, l.cash_row, l.category_key, l.parent_key,
       sum(l.amount_minor)::bigint AS amount_minor
FROM (
    SELECT e.id AS entry_id, e.occurred_on, n.currency, -p.amount_minor AS amount_minor,
           CASE
               -- A fee paid outside managed cash never touches cash: it nets off the transfer.
               WHEN e.event_type = 'transfer' AND (a.kind <> 'expense' OR n.net > 0)
                   THEN CASE WHEN n.net > 0 THEN 'transfer_in' ELSE 'transfer_out' END
               WHEN a.kind = 'income' THEN 'income'
               WHEN a.kind = 'expense' THEN CASE WHEN n.net > 0 THEN 'refund' ELSE 'expense' END
               WHEN a.kind = 'receivable' THEN CASE WHEN n.net > 0 THEN 'collected' ELSE 'lent' END
               WHEN a.kind IN ('payable', 'loan') THEN CASE WHEN n.net > 0 THEN 'borrowed' ELSE 'repaid' END
               WHEN a.kind = 'credit_card' THEN 'card_payment'
               WHEN a.kind = 'deposit' THEN CASE WHEN n.net > 0 THEN 'deposit_returned' ELSE 'deposit_paid' END
               WHEN a.category_key = 'fx_trading' THEN CASE WHEN n.net > 0 THEN 'exchange_in' ELSE 'exchange_out' END
               WHEN a.category_key = 'balance_adjustment' THEN CASE WHEN n.net > 0 THEN 'adjustment_in' ELSE 'adjustment_out' END
           END AS cash_row,
           CASE WHEN a.kind = 'income' OR (a.kind = 'expense' AND n.net < 0) THEN a.category_key END AS category_key,
           CASE WHEN a.kind = 'expense' AND n.net < 0 THEN parent.category_key END AS parent_key
    FROM entries e
    CROSS JOIN LATERAL (
        SELECT cp.currency, sum(cp.amount_minor) AS net
        FROM postings cp JOIN accounts ca ON ca.id = cp.account_id
        WHERE cp.entry_id = e.id AND ca.is_cash
        GROUP BY cp.currency HAVING sum(cp.amount_minor) <> 0
    ) n
    JOIN postings p ON p.entry_id = e.id AND p.currency = n.currency
    JOIN accounts a ON a.id = p.account_id AND NOT a.is_cash
    LEFT JOIN accounts parent ON parent.id = a.parent_id
    WHERE e.status <> 'void' AND e.event_type <> 'opening_balance'
) l
GROUP BY l.entry_id, l.occurred_on, l.currency, l.cash_row, l.category_key, l.parent_key;
GRANT SELECT ON cash_flow_lines TO cashflow_app;
