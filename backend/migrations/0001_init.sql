CREATE EXTENSION IF NOT EXISTS citext;

CREATE TABLE currencies (
    code       char(3)  PRIMARY KEY,
    minor_unit smallint NOT NULL CHECK (minor_unit BETWEEN 0 AND 4)
);

INSERT INTO currencies (code, minor_unit) VALUES
    ('KRW', 0),
    ('VND', 0),
    ('CNY', 2),
    ('USD', 2);
