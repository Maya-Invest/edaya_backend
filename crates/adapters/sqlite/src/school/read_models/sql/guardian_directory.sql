-- Count and page the same authorized rows, even for an offset beyond the last match.
WITH links AS (SELECT r.* FROM {links}),
children AS (SELECT r.id,r.name_key FROM {children}),
matched AS MATERIALIZED (
    SELECT r.rowid AS rid FROM {guardians} AND (?2='' OR instr(r.search_key,?2)>0)
), page AS (
    SELECT r.doc FROM matched m JOIN guardians r ON r.rowid=m.rid
    ORDER BY {order} LIMIT ?4 OFFSET ?5
)
SELECT json_array((SELECT count(*) FROM matched),json_group_array(json(doc))) AS doc FROM page
