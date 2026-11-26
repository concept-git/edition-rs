-- A site can mount more than one space, and one space can be mounted on
-- more than one site. The same space still mounts only once on a given site.
-- Page paths stay on the space; this table does not store a mount path.

ALTER TABLE delivery.mounts DROP CONSTRAINT mounts_one_site;

ALTER TABLE delivery.mounts
    ADD CONSTRAINT mounts_site_space UNIQUE (site_id, space_id);
