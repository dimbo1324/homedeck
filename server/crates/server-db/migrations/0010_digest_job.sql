-- One digest per build job.
--
-- A build is delivered at least once. The job's event id on the row lets a second delivery find
-- the digest that the first one started instead of writing another: a crash between the draft and
-- the acknowledgement used to leave two drafts of one period.
ALTER TABLE digests ADD COLUMN job_id text;
CREATE UNIQUE INDEX digests_job_id ON digests (job_id);
