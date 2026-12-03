CREATE VIRTUAL TABLE documents_fts USING fts5(
  title,body,category,tags,content='documents',content_rowid='id',
  tokenize='unicode61',prefix='2 3'
);
CREATE TRIGGER documents_insert_fts AFTER INSERT ON documents BEGIN
  INSERT INTO documents_fts(rowid,title,body,category,tags)
    VALUES (new.id,new.title,new.body,new.category,new.tags);
END;
CREATE TRIGGER documents_update_fts AFTER UPDATE OF title,body,category,tags ON documents BEGIN
  INSERT INTO documents_fts(documents_fts,rowid,title,body,category,tags)
    VALUES ('delete',old.id,old.title,old.body,old.category,old.tags);
  INSERT INTO documents_fts(rowid,title,body,category,tags)
    VALUES (new.id,new.title,new.body,new.category,new.tags);
END;
CREATE TRIGGER documents_delete_fts AFTER DELETE ON documents BEGIN
  INSERT INTO documents_fts(documents_fts,rowid,title,body,category,tags)
    VALUES ('delete',old.id,old.title,old.body,old.category,old.tags);
END;
INSERT INTO documents_fts(documents_fts) VALUES ('rebuild');
