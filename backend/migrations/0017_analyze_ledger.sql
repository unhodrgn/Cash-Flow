-- After a large import the planner still thinks the ledger is empty, and reports take minutes until
-- autovacuum comes by. MAINTAIN would let cashflow_app run ANALYZE, but also lock whole tables.

CREATE FUNCTION analyze_ledger() RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
  ANALYZE accounts, entries, postings, entry_links;
END $$;

REVOKE ALL ON FUNCTION analyze_ledger() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION analyze_ledger() TO cashflow_app;
