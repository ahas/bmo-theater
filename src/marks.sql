-- Which members' relations stand written in the account service (docs/design.md, 「Who reads and changes」):
-- one mark per member object, and one per grant. A member without one is written at the next start.
CREATE TABLE public.relation_marks (
    mark text NOT NULL,
    CONSTRAINT relation_marks_pkey PRIMARY KEY (mark)
);
