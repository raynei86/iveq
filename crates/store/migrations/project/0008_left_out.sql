-- Why a chapter is not translated, such as a copyright page. NULL for the story.
ALTER TABLE chapters ADD COLUMN left_out TEXT
  CHECK (left_out IN ('title_page','contents','copyright','credits','author','chosen'));
