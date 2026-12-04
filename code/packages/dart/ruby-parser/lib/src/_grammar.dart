// AUTO-GENERATED FILE - DO NOT EDIT
// Sources: code/grammars/ruby/ruby.grammar + ruby<release>.grammar; inventory from releases.csv
// Regenerate with: dart tool/emit_grammar.dart
library;

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

/// Releases with a pair, in inventory (date) order.
const List<String> parserSupportedReleases = [
  '0.49',
  '0.50',
  '3.3.5',
  '3.3.6',
  '3.3.7',
];

/// Every inventory row as (release, grammar_stage), in inventory order.
const List<(String, String)> parserInventory = [
  ('0.49', 'P'),
  ('0.50', 'P'),
  ('0.51', 'none'),
  ('0.54', 'none'),
  ('0.52', 'none'),
  ('0.55', 'none'),
  ('0.56', 'none'),
  ('0.60', 'none'),
  ('0.62', 'none'),
  ('0.63', 'none'),
  ('0.64', 'none'),
  ('0.65', 'none'),
  ('0.66', 'none'),
  ('0.67', 'none'),
  ('0.68', 'none'),
  ('0.69', 'none'),
  ('0.71', 'none'),
  ('0.72', 'none'),
  ('0.73', 'none'),
  ('0.76', 'none'),
  ('0.95', 'none'),
  ('0.99.4-961224', 'none'),
  ('1.0-961225', 'none'),
  ('1.0-971002', 'none'),
  ('1.0-971003', 'none'),
  ('1.0-971015', 'none'),
  ('1.0-971021', 'none'),
  ('1.0-971118', 'none'),
  ('1.0-971125', 'none'),
  ('1.0-971204', 'none'),
  ('1.0-971209', 'none'),
  ('1.0-971225', 'none'),
  ('1.0', 'none'),
  ('1.1', 'none'),
  ('1.1b6', 'none'),
  ('1.1b7', 'none'),
  ('1.1b8', 'none'),
  ('1.1b9', 'none'),
  ('1.1b9_07', 'none'),
  ('1.1b9_08', 'none'),
  ('1.1b9_11', 'none'),
  ('1.1b9_12', 'none'),
  ('1.1b9_13', 'none'),
  ('1.1b9_15', 'none'),
  ('1.1b9_16', 'none'),
  ('1.1b9_18', 'none'),
  ('1.1b9_20', 'none'),
  ('1.1b9_22', 'none'),
  ('1.1b9_23', 'none'),
  ('1.1b9_24', 'none'),
  ('1.1b9_25', 'none'),
  ('1.1b9_26', 'none'),
  ('1.1b9_27', 'none'),
  ('1.1b9_28', 'none'),
  ('1.1b9_30', 'none'),
  ('1.1b9_31', 'none'),
  ('1.1c0', 'none'),
  ('1.1c1', 'none'),
  ('1.1c2', 'none'),
  ('1.1c3', 'none'),
  ('1.1c4', 'none'),
  ('1.1c5', 'none'),
  ('1.1c6', 'none'),
  ('1.1c7', 'none'),
  ('1.1c8', 'none'),
  ('1.1c9', 'none'),
  ('1.1c9_1', 'none'),
  ('1.1d0', 'none'),
  ('1.2.1', 'none'),
  ('1.2.1-repack', 'none'),
  ('1.2.2-pr1', 'none'),
  ('1.1d1', 'none'),
  ('1.2.2', 'none'),
  ('1.3.1-990126', 'none'),
  ('1.3.1-990127', 'none'),
  ('1.3.1-990128', 'none'),
  ('1.3.1-990201', 'none'),
  ('1.3.1-990203', 'none'),
  ('1.3.1-990205', 'none'),
  ('1.3.1-990209', 'none'),
  ('1.3.1-990210', 'none'),
  ('1.3.1-990212', 'none'),
  ('1.3.1-990215', 'none'),
  ('1.3.1-990224', 'none'),
  ('1.3.1-990225', 'none'),
  ('1.2.4', 'none'),
  ('1.2.5', 'none'),
  ('1.3.3-990507', 'none'),
  ('1.3.3-990513', 'none'),
  ('1.3.3-990518', 'none'),
  ('1.3.4-990531', 'none'),
  ('1.3.4-990611', 'none'),
  ('1.2.6', 'none'),
  ('1.3.4-990624', 'none'),
  ('1.3.4-990625', 'none'),
  ('1.2.6-repack', 'none'),
  ('1.3.5', 'none'),
  ('1.3.6', 'none'),
  ('1.3.6-repack', 'none'),
  ('1.3.7', 'none'),
  ('1.4.0', 'none'),
  ('1.4.1', 'none'),
  ('1.4.2', 'none'),
  ('1.4.3-preview1', 'none'),
  ('1.5.0', 'none'),
  ('1.4.3', 'none'),
  ('1.4.4', 'none'),
  ('1.4.5', 'none'),
  ('1.4.6', 'none'),
  ('1.6.0', 'none'),
  ('1.6.1', 'none'),
  ('1.6.2', 'none'),
  ('1.6.3', 'none'),
  ('1.6.4-preview1', 'none'),
  ('1.6.4-preview2', 'none'),
  ('1.6.4-preview3', 'none'),
  ('1.6.4-preview4', 'none'),
  ('1.7.1', 'none'),
  ('1.6.4', 'none'),
  ('1.6.5', 'none'),
  ('1.6.6', 'none'),
  ('1.6.7', 'none'),
  ('1.6.8', 'none'),
  ('1.8.0-preview1', 'none'),
  ('1.8.0-preview2', 'none'),
  ('1.8.0-preview3', 'none'),
  ('1.8.0-preview4', 'none'),
  ('1.8.0-preview5', 'none'),
  ('1.8.0-preview6', 'none'),
  ('1.8.0-preview7', 'none'),
  ('1.8.0', 'none'),
  ('1.8.1-preview1', 'none'),
  ('1.8.1-preview2', 'none'),
  ('1.8.1-preview3', 'none'),
  ('1.8.1-preview4', 'none'),
  ('1.8.1', 'none'),
  ('1.8.2-preview1', 'none'),
  ('1.8.2-preview2', 'none'),
  ('1.8.2-preview3', 'none'),
  ('1.8.2-preview4', 'none'),
  ('1.8.2', 'none'),
  ('1.8.3-preview1', 'none'),
  ('1.8.3-preview2', 'none'),
  ('1.8.3-preview3', 'none'),
  ('1.8.3', 'none'),
  ('1.8.4-preview1', 'none'),
  ('1.8.4-preview2', 'none'),
  ('1.8.4', 'none'),
  ('1.8.5-preview1', 'none'),
  ('1.8.5-preview2', 'none'),
  ('1.8.5-preview3', 'none'),
  ('1.8.5-preview4', 'none'),
  ('1.8.5-preview5', 'none'),
  ('1.8.5', 'none'),
  ('1.8.5-p1', 'none'),
  ('1.8.5-p2', 'none'),
  ('1.8.5-p3', 'none'),
  ('1.8.5-p4', 'none'),
  ('1.8.5-p5', 'none'),
  ('1.8.5-p6', 'none'),
  ('1.8.5-p7', 'none'),
  ('1.8.5-p8', 'none'),
  ('1.8.5-p9', 'none'),
  ('1.8.5-p10', 'none'),
  ('1.8.5-p11', 'none'),
  ('1.8.5-p12', 'none'),
  ('1.8.5-p13', 'none'),
  ('1.8.5-p14', 'none'),
  ('1.8.5-p15', 'none'),
  ('1.8.5-p16', 'none'),
  ('1.8.5-p17', 'none'),
  ('1.8.5-p18', 'none'),
  ('1.8.5-p19', 'none'),
  ('1.8.5-p20', 'none'),
  ('1.8.6-preview1', 'none'),
  ('1.8.5-p21', 'none'),
  ('1.8.5-p22', 'none'),
  ('1.8.5-p23', 'none'),
  ('1.8.5-p24', 'none'),
  ('1.8.6-preview2', 'none'),
  ('1.8.6-preview3', 'none'),
  ('1.8.5-p25', 'none'),
  ('1.8.5-p26', 'none'),
  ('1.8.5-p27', 'none'),
  ('1.8.5-p28', 'none'),
  ('1.8.5-p29', 'none'),
  ('1.8.5-p30', 'none'),
  ('1.8.5-p31', 'none'),
  ('1.8.5-p32', 'none'),
  ('1.8.5-p33', 'none'),
  ('1.8.6', 'none'),
  ('1.8.5-p34', 'none'),
  ('1.8.5-p35', 'none'),
  ('1.8.5-p36', 'none'),
  ('1.8.5-p37', 'none'),
  ('1.8.6-p1', 'none'),
  ('1.8.6-p2', 'none'),
  ('1.8.6-p4', 'none'),
  ('1.8.5-p39', 'none'),
  ('1.8.5-p40', 'none'),
  ('1.8.5-p41', 'none'),
  ('1.8.5-p42', 'none'),
  ('1.8.5-p43', 'none'),
  ('1.8.5-p44', 'none'),
  ('1.8.5-p45', 'none'),
  ('1.8.5-p46', 'none'),
  ('1.8.5-p47', 'none'),
  ('1.8.5-p48', 'none'),
  ('1.8.5-p49', 'none'),
  ('1.8.6-p5', 'none'),
  ('1.8.6-p6', 'none'),
  ('1.8.6-p7', 'none'),
  ('1.8.6-p8', 'none'),
  ('1.8.6-p9', 'none'),
  ('1.8.6-p10', 'none'),
  ('1.8.6-p12', 'none'),
  ('1.8.6-p13', 'none'),
  ('1.8.6-p14', 'none'),
  ('1.8.6-p15', 'none'),
  ('1.8.6-p16', 'none'),
  ('1.8.6-p17', 'none'),
  ('1.8.6-p18', 'none'),
  ('1.8.6-p19', 'none'),
  ('1.8.6-p20', 'none'),
  ('1.8.6-p21', 'none'),
  ('1.8.6-p22', 'none'),
  ('1.8.6-p23', 'none'),
  ('1.8.6-p24', 'none'),
  ('1.8.6-p25', 'none'),
  ('1.8.6-p26', 'none'),
  ('1.8.6-p27', 'none'),
  ('1.8.5-p51', 'none'),
  ('1.8.6-p32', 'none'),
  ('1.8.6-p33', 'none'),
  ('1.8.6-p34', 'none'),
  ('1.8.6-p35', 'none'),
  ('1.8.6-p30', 'none'),
  ('1.8.6-p31', 'none'),
  ('1.8.5-p52', 'none'),
  ('1.8.6-p36', 'none'),
  ('1.8.5-p53', 'none'),
  ('1.8.6-p37', 'none'),
  ('1.8.6-p38', 'none'),
  ('1.8.6-p39', 'none'),
  ('1.8.6-p40', 'none'),
  ('1.8.5-p73', 'none'),
  ('1.8.5-p72', 'none'),
  ('1.8.5-p70', 'none'),
  ('1.8.5-p69', 'none'),
  ('1.8.5-p68', 'none'),
  ('1.8.5-p67', 'none'),
  ('1.8.5-p66', 'none'),
  ('1.8.5-p65', 'none'),
  ('1.8.5-p64', 'none'),
  ('1.8.5-p63', 'none'),
  ('1.8.5-p62', 'none'),
  ('1.8.5-p61', 'none'),
  ('1.8.5-p60', 'none'),
  ('1.8.5-p59', 'none'),
  ('1.8.5-p58', 'none'),
  ('1.8.5-p57', 'none'),
  ('1.8.5-p56', 'none'),
  ('1.8.5-p54', 'none'),
  ('1.8.5-p55', 'none'),
  ('1.8.5-p74', 'none'),
  ('1.8.5-p75', 'none'),
  ('1.8.5-p76', 'none'),
  ('1.8.5-p77', 'none'),
  ('1.8.5-p78', 'none'),
  ('1.8.5-p79', 'none'),
  ('1.8.5-p80', 'none'),
  ('1.8.5-p81', 'none'),
  ('1.8.5-p82', 'none'),
  ('1.8.5-p83', 'none'),
  ('1.8.5-p84', 'none'),
  ('1.8.5-p85', 'none'),
  ('1.8.5-p86', 'none'),
  ('1.8.5-p87', 'none'),
  ('1.8.5-p88', 'none'),
  ('1.8.5-p89', 'none'),
  ('1.8.5-p90', 'none'),
  ('1.8.5-p91', 'none'),
  ('1.8.5-p92', 'none'),
  ('1.8.5-p93', 'none'),
  ('1.8.5-p94', 'none'),
  ('1.8.5-p95', 'none'),
  ('1.8.5-p96', 'none'),
  ('1.8.5-p97', 'none'),
  ('1.8.6-p41', 'none'),
  ('1.8.6-p42', 'none'),
  ('1.8.6-p43', 'none'),
  ('1.8.6-p44', 'none'),
  ('1.8.6-p45', 'none'),
  ('1.8.6-p46', 'none'),
  ('1.8.6-p47', 'none'),
  ('1.8.6-p48', 'none'),
  ('1.8.6-p49', 'none'),
  ('1.8.6-p50', 'none'),
  ('1.8.6-p51', 'none'),
  ('1.8.6-p52', 'none'),
  ('1.8.6-p53', 'none'),
  ('1.8.6-p54', 'none'),
  ('1.8.6-p55', 'none'),
  ('1.8.6-p56', 'none'),
  ('1.8.6-p57', 'none'),
  ('1.8.6-p58', 'none'),
  ('1.8.6-p59', 'none'),
  ('1.8.6-p60', 'none'),
  ('1.8.6-p63', 'none'),
  ('1.8.6-p64', 'none'),
  ('1.8.6-p65', 'none'),
  ('1.8.6-p66', 'none'),
  ('1.8.6-p67', 'none'),
  ('1.8.6-p68', 'none'),
  ('1.8.6-p69', 'none'),
  ('1.8.6-p70', 'none'),
  ('1.8.5-p71', 'none'),
  ('1.8.6-p72', 'none'),
  ('1.8.6-p73', 'none'),
  ('1.8.6-p74', 'none'),
  ('1.8.6-p75', 'none'),
  ('1.8.6-p76', 'none'),
  ('1.8.6-p77', 'none'),
  ('1.8.6-p78', 'none'),
  ('1.8.6-p79', 'none'),
  ('1.8.6-p80', 'none'),
  ('1.8.6-p81', 'none'),
  ('1.8.6-p82', 'none'),
  ('1.8.6-p83', 'none'),
  ('1.8.6-p84', 'none'),
  ('1.8.6-p85', 'none'),
  ('1.8.6-p86', 'none'),
  ('1.8.6-p87', 'none'),
  ('1.8.6-p88', 'none'),
  ('1.8.6-p89', 'none'),
  ('1.8.6-p5001', 'none'),
  ('1.8.5-p98', 'none'),
  ('1.8.5-p99', 'none'),
  ('1.8.5-p100', 'none'),
  ('1.8.5-p101', 'none'),
  ('1.8.5-p102', 'none'),
  ('1.8.5-p103', 'none'),
  ('1.8.5-p104', 'none'),
  ('1.8.5-p105', 'none'),
  ('1.8.5-p106', 'none'),
  ('1.8.5-p107', 'none'),
  ('1.8.5-p108', 'none'),
  ('1.8.5-p109', 'none'),
  ('1.8.6-p90', 'none'),
  ('1.8.6-p91', 'none'),
  ('1.8.6-p92', 'none'),
  ('1.8.6-p93', 'none'),
  ('1.8.6-p94', 'none'),
  ('1.8.6-p95', 'none'),
  ('1.8.6-p96', 'none'),
  ('1.8.6-p97', 'none'),
  ('1.8.6-p98', 'none'),
  ('1.8.6-p99', 'none'),
  ('1.8.6-p100', 'none'),
  ('1.8.6-p101', 'none'),
  ('1.8.5-p110', 'none'),
  ('1.8.6-p102', 'none'),
  ('1.8.5-p111', 'none'),
  ('1.8.6-p103', 'none'),
  ('1.8.6-p104', 'none'),
  ('1.8.6-p105', 'none'),
  ('1.8.6-p106', 'none'),
  ('1.8.6-p107', 'none'),
  ('1.8.6-p109', 'none'),
  ('1.8.5-p113', 'none'),
  ('1.8.6-p110', 'none'),
  ('1.8.5-p114', 'none'),
  ('1.8.6-p111', 'none'),
  ('1.8.6-p112', 'none'),
  ('1.8.6-p113', 'none'),
  ('1.9.0-0', 'none'),
  ('1.9.0-1', 'none'),
  ('1.8.6-p114', 'none'),
  ('1.8.5-p115', 'none'),
  ('1.8.7-preview1', 'none'),
  ('1.8.7-preview2', 'none'),
  ('1.8.5-p116', 'none'),
  ('1.8.6-p115', 'none'),
  ('1.8.7-preview3', 'none'),
  ('1.8.7-preview4', 'none'),
  ('1.8.7', 'none'),
  ('1.8.5-p122', 'none'),
  ('1.8.6-p121', 'none'),
  ('1.8.5-p123', 'none'),
  ('1.8.6-p122', 'none'),
  ('1.8.5-p124', 'none'),
  ('1.8.6-p123', 'none'),
  ('1.8.5-p125', 'none'),
  ('1.8.6-p124', 'none'),
  ('1.8.5-p126', 'none'),
  ('1.8.6-p125', 'none'),
  ('1.8.5-p127', 'none'),
  ('1.8.6-p126', 'none'),
  ('1.8.5-p128', 'none'),
  ('1.8.6-p127', 'none'),
  ('1.8.5-p129', 'none'),
  ('1.8.6-p128', 'none'),
  ('1.8.7-p7', 'none'),
  ('1.8.5-p130', 'none'),
  ('1.8.6-p129', 'none'),
  ('1.8.5-p131', 'none'),
  ('1.8.6-p130', 'none'),
  ('1.8.5-p132', 'none'),
  ('1.8.5-p133', 'none'),
  ('1.8.6-p131', 'none'),
  ('1.8.5-p134', 'none'),
  ('1.8.6-p132', 'none'),
  ('1.8.6-p133', 'none'),
  ('1.8.5-p135', 'none'),
  ('1.8.6-p134', 'none'),
  ('1.8.5-p136', 'none'),
  ('1.8.6-p135', 'none'),
  ('1.8.5-p137', 'none'),
  ('1.8.6-p136', 'none'),
  ('1.8.5-p138', 'none'),
  ('1.8.6-p137', 'none'),
  ('1.8.5-p139', 'none'),
  ('1.8.6-p138', 'none'),
  ('1.8.5-p140', 'none'),
  ('1.8.6-p139', 'none'),
  ('1.8.5-p141', 'none'),
  ('1.8.6-p140', 'none'),
  ('1.8.5-p142', 'none'),
  ('1.8.6-p141', 'none'),
  ('1.8.5-p145', 'none'),
  ('1.8.6-p144', 'none'),
  ('1.8.5-p146', 'none'),
  ('1.8.6-p145', 'none'),
  ('1.8.5-p147', 'none'),
  ('1.8.6-p146', 'none'),
  ('1.8.5-p148', 'none'),
  ('1.8.6-p147', 'none'),
  ('1.8.5-p149', 'none'),
  ('1.8.6-p148', 'none'),
  ('1.8.5-p150', 'none'),
  ('1.8.6-p149', 'none'),
  ('1.8.5-p151', 'none'),
  ('1.8.6-p150', 'none'),
  ('1.8.6-p151', 'none'),
  ('1.8.5-p153', 'none'),
  ('1.8.6-p153', 'none'),
  ('1.8.5-p154', 'none'),
  ('1.8.6-p154', 'none'),
  ('1.8.5-p155', 'none'),
  ('1.8.6-p155', 'none'),
  ('1.8.5-p156', 'none'),
  ('1.8.6-p156', 'none'),
  ('1.8.5-p157', 'none'),
  ('1.8.6-p157', 'none'),
  ('1.8.5-p158', 'none'),
  ('1.8.6-p158', 'none'),
  ('1.8.5-p159', 'none'),
  ('1.8.6-p159', 'none'),
  ('1.8.5-p160', 'none'),
  ('1.8.6-p160', 'none'),
  ('1.8.5-p161', 'none'),
  ('1.8.6-p161', 'none'),
  ('1.8.5-p162', 'none'),
  ('1.8.6-p162', 'none'),
  ('1.8.6-p163', 'none'),
  ('1.8.5-p163', 'none'),
  ('1.8.6-p164', 'none'),
  ('1.8.5-p164', 'none'),
  ('1.8.6-p165', 'none'),
  ('1.8.5-p165', 'none'),
  ('1.8.6-p166', 'none'),
  ('1.8.5-p166', 'none'),
  ('1.8.6-p167', 'none'),
  ('1.8.7-p17', 'none'),
  ('1.8.5-p167', 'none'),
  ('1.8.6-p168', 'none'),
  ('1.8.5-p168', 'none'),
  ('1.8.6-p169', 'none'),
  ('1.8.5-p169', 'none'),
  ('1.8.6-p170', 'none'),
  ('1.8.5-p170', 'none'),
  ('1.8.6-p171', 'none'),
  ('1.8.5-p171', 'none'),
  ('1.8.6-p172', 'none'),
  ('1.8.5-p172', 'none'),
  ('1.8.6-p173', 'none'),
  ('1.8.5-p173', 'none'),
  ('1.8.6-p174', 'none'),
  ('1.8.5-p174', 'none'),
  ('1.8.6-p175', 'none'),
  ('1.8.5-p175', 'none'),
  ('1.8.6-p176', 'none'),
  ('1.8.5-p176', 'none'),
  ('1.8.6-p177', 'none'),
  ('1.8.5-p177', 'none'),
  ('1.8.6-p178', 'none'),
  ('1.8.5-p178', 'none'),
  ('1.8.6-p179', 'none'),
  ('1.8.5-p179', 'none'),
  ('1.8.6-p180', 'none'),
  ('1.8.5-p180', 'none'),
  ('1.8.6-p181', 'none'),
  ('1.8.5-p181', 'none'),
  ('1.8.6-p182', 'none'),
  ('1.8.5-p182', 'none'),
  ('1.8.6-p183', 'none'),
  ('1.8.5-p183', 'none'),
  ('1.8.6-p184', 'none'),
  ('1.8.5-p184', 'none'),
  ('1.8.6-p185', 'none'),
  ('1.8.5-p185', 'none'),
  ('1.8.6-p186', 'none'),
  ('1.8.5-p186', 'none'),
  ('1.8.6-p187', 'none'),
  ('1.8.5-p187', 'none'),
  ('1.8.6-p188', 'none'),
  ('1.8.5-p188', 'none'),
  ('1.8.6-p189', 'none'),
  ('1.8.5-p189', 'none'),
  ('1.8.6-p190', 'none'),
  ('1.8.5-p190', 'none'),
  ('1.8.6-p191', 'none'),
  ('1.8.5-p191', 'none'),
  ('1.8.6-p192', 'none'),
  ('1.8.5-p192', 'none'),
  ('1.8.6-p193', 'none'),
  ('1.8.5-p193', 'none'),
  ('1.8.6-p194', 'none'),
  ('1.8.5-p194', 'none'),
  ('1.8.6-p195', 'none'),
  ('1.8.5-p195', 'none'),
  ('1.8.6-p196', 'none'),
  ('1.8.5-p196', 'none'),
  ('1.8.6-p197', 'none'),
  ('1.8.5-p197', 'none'),
  ('1.8.6-p198', 'none'),
  ('1.8.5-p198', 'none'),
  ('1.8.6-p199', 'none'),
  ('1.8.5-p199', 'none'),
  ('1.8.6-p200', 'none'),
  ('1.8.5-p200', 'none'),
  ('1.8.6-p201', 'none'),
  ('1.8.5-p201', 'none'),
  ('1.8.6-p202', 'none'),
  ('1.8.5-p202', 'none'),
  ('1.8.6-p203', 'none'),
  ('1.8.5-p203', 'none'),
  ('1.8.6-p204', 'none'),
  ('1.8.5-p204', 'none'),
  ('1.8.6-p205', 'none'),
  ('1.8.5-p205', 'none'),
  ('1.8.6-p206', 'none'),
  ('1.8.5-p206', 'none'),
  ('1.8.6-p207', 'none'),
  ('1.8.5-p207', 'none'),
  ('1.8.6-p208', 'none'),
  ('1.8.5-p208', 'none'),
  ('1.8.6-p209', 'none'),
  ('1.8.5-p209', 'none'),
  ('1.8.6-p210', 'none'),
  ('1.8.5-p210', 'none'),
  ('1.8.6-p211', 'none'),
  ('1.8.5-p211', 'none'),
  ('1.8.6-p212', 'none'),
  ('1.8.5-p212', 'none'),
  ('1.8.6-p213', 'none'),
  ('1.8.5-p213', 'none'),
  ('1.8.6-p214', 'none'),
  ('1.8.5-p214', 'none'),
  ('1.8.6-p215', 'none'),
  ('1.8.5-p215', 'none'),
  ('1.8.6-p216', 'none'),
  ('1.8.5-p216', 'none'),
  ('1.8.6-p217', 'none'),
  ('1.8.5-p217', 'none'),
  ('1.8.6-p218', 'none'),
  ('1.8.5-p218', 'none'),
  ('1.8.6-p219', 'none'),
  ('1.8.5-p219', 'none'),
  ('1.8.6-p220', 'none'),
  ('1.8.5-p220', 'none'),
  ('1.8.6-p221', 'none'),
  ('1.8.5-p221', 'none'),
  ('1.8.6-p222', 'none'),
  ('1.8.5-p222', 'none'),
  ('1.8.5-p223', 'none'),
  ('1.8.5-p224', 'none'),
  ('1.8.6-p223', 'none'),
  ('1.8.6-p224', 'none'),
  ('1.8.5-p225', 'none'),
  ('1.8.5-p226', 'none'),
  ('1.8.6-p225', 'none'),
  ('1.8.5-p227', 'none'),
  ('1.8.6-p226', 'none'),
  ('1.8.5-p228', 'none'),
  ('1.8.6-p227', 'none'),
  ('1.8.7-p228', 'none'),
  ('1.8.5-p229', 'none'),
  ('1.8.6-p228', 'none'),
  ('1.8.7-p20', 'none'),
  ('1.8.6-p229', 'none'),
  ('1.8.5-p230', 'none'),
  ('1.8.7-p21', 'none'),
  ('1.9.0-2', 'none'),
  ('1.8.5-p231', 'none'),
  ('1.8.6-p230', 'none'),
  ('1.8.7-p22', 'none'),
  ('1.8.6-p231', 'none'),
  ('1.8.6-p232', 'none'),
  ('1.8.6-p233', 'none'),
  ('1.8.6-p234', 'none'),
  ('1.8.6-p235', 'none'),
  ('1.8.6-p236', 'none'),
  ('1.8.7-p23', 'none'),
  ('1.8.6-p237', 'none'),
  ('1.8.6-p238', 'none'),
  ('1.8.6-p239', 'none'),
  ('1.8.6-p240', 'none'),
  ('1.8.6-p241', 'none'),
  ('1.8.7-p24', 'none'),
  ('1.8.6-p242', 'none'),
  ('1.8.7-p25', 'none'),
  ('1.8.6-p243', 'none'),
  ('1.8.7-p26', 'none'),
  ('1.8.6-p244', 'none'),
  ('1.8.7-p27', 'none'),
  ('1.8.6-p245', 'none'),
  ('1.8.7-p28', 'none'),
  ('1.8.6-p246', 'none'),
  ('1.8.7-p29', 'none'),
  ('1.8.6-p247', 'none'),
  ('1.8.7-p30', 'none'),
  ('1.8.7-p31', 'none'),
  ('1.8.6-p248', 'none'),
  ('1.8.6-p249', 'none'),
  ('1.8.7-p32', 'none'),
  ('1.8.6-p250', 'none'),
  ('1.8.7-p33', 'none'),
  ('1.8.6-p251', 'none'),
  ('1.8.7-p34', 'none'),
  ('1.8.6-p252', 'none'),
  ('1.8.7-p35', 'none'),
  ('1.8.6-p253', 'none'),
  ('1.8.7-p36', 'none'),
  ('1.8.5-p254', 'none'),
  ('1.8.7-p37', 'none'),
  ('1.8.6-p255', 'none'),
  ('1.8.7-p38', 'none'),
  ('1.8.6-p256', 'none'),
  ('1.8.7-p39', 'none'),
  ('1.8.6-p257', 'none'),
  ('1.8.7-p40', 'none'),
  ('1.8.6-p258', 'none'),
  ('1.8.6-p259', 'none'),
  ('1.8.7-p41', 'none'),
  ('1.8.6-p260', 'none'),
  ('1.8.7-p42', 'none'),
  ('1.8.6-p261', 'none'),
  ('1.8.7-p43', 'none'),
  ('1.8.6-p262', 'none'),
  ('1.8.7-p44', 'none'),
  ('1.8.6-p263', 'none'),
  ('1.8.7-p45', 'none'),
  ('1.8.6-p264', 'none'),
  ('1.8.7-p46', 'none'),
  ('1.8.5-p265', 'none'),
  ('1.8.6-p265', 'none'),
  ('1.8.7-p47', 'none'),
  ('1.8.6-p266', 'none'),
  ('1.8.6-p267', 'none'),
  ('1.8.7-p48', 'none'),
  ('1.8.6-p268', 'none'),
  ('1.8.7-p49', 'none'),
  ('1.8.7-p50', 'none'),
  ('1.8.6-p269', 'none'),
  ('1.8.6-p270', 'none'),
  ('1.8.7-p51', 'none'),
  ('1.8.6-p271', 'none'),
  ('1.8.7-p52', 'none'),
  ('1.8.6-p272', 'none'),
  ('1.8.7-p53', 'none'),
  ('1.8.7-p54', 'none'),
  ('1.8.6-p273', 'none'),
  ('1.8.7-p55', 'none'),
  ('1.8.7-p56', 'none'),
  ('1.8.6-p274', 'none'),
  ('1.8.7-p57', 'none'),
  ('1.8.6-p275', 'none'),
  ('1.8.7-p58', 'none'),
  ('1.8.6-p276', 'none'),
  ('1.8.7-p59', 'none'),
  ('1.8.7-p60', 'none'),
  ('1.8.6-p277', 'none'),
  ('1.8.7-p61', 'none'),
  ('1.8.6-p278', 'none'),
  ('1.8.7-p62', 'none'),
  ('1.8.6-p279', 'none'),
  ('1.8.7-p63', 'none'),
  ('1.9.0-3', 'none'),
  ('1.8.6-p280', 'none'),
  ('1.8.7-p64', 'none'),
  ('1.8.6-p281', 'none'),
  ('1.8.7-p65', 'none'),
  ('1.8.6-p282', 'none'),
  ('1.8.7-p66', 'none'),
  ('1.8.6-p283', 'none'),
  ('1.8.7-p67', 'none'),
  ('1.8.6-p284', 'none'),
  ('1.8.7-p68', 'none'),
  ('1.8.6-p285', 'none'),
  ('1.8.7-p69', 'none'),
  ('1.8.7-p70', 'none'),
  ('1.8.6-p286', 'none'),
  ('1.8.7-p71', 'none'),
  ('1.8.6-p287', 'none'),
  ('1.8.7-p72', 'none'),
  ('1.9.0-4', 'none'),
  ('1.9.0-5', 'none'),
  ('1.9.1-preview1', 'none'),
  ('1.8.7-p73', 'none'),
  ('1.9.1-preview2', 'none'),
  ('1.9.1-rc1', 'none'),
  ('1.8.6-p288', 'none'),
  ('1.8.7-p74', 'none'),
  ('1.8.7-p75', 'none'),
  ('1.8.6-p289', 'none'),
  ('1.8.7-p76', 'none'),
  ('1.8.6-p290', 'none'),
  ('1.8.7-p77', 'none'),
  ('1.8.6-p291', 'none'),
  ('1.8.7-p78', 'none'),
  ('1.8.6-p292', 'none'),
  ('1.8.7-p79', 'none'),
  ('1.8.6-p293', 'none'),
  ('1.8.7-p80', 'none'),
  ('1.8.6-p294', 'none'),
  ('1.8.7-p81', 'none'),
  ('1.8.6-p295', 'none'),
  ('1.8.7-p82', 'none'),
  ('1.8.6-p296', 'none'),
  ('1.8.7-p83', 'none'),
  ('1.8.6-p297', 'none'),
  ('1.8.7-p84', 'none'),
  ('1.8.6-p298', 'none'),
  ('1.8.7-p85', 'none'),
  ('1.8.6-p299', 'none'),
  ('1.8.7-p86', 'none'),
  ('1.8.6-p300', 'none'),
  ('1.8.7-p87', 'none'),
  ('1.8.6-p301', 'none'),
  ('1.8.6-p302', 'none'),
  ('1.8.7-p88', 'none'),
  ('1.8.6-p303', 'none'),
  ('1.8.7-p89', 'none'),
  ('1.8.6-p304', 'none'),
  ('1.8.7-p90', 'none'),
  ('1.9.1-rc2', 'none'),
  ('1.8.6-p305', 'none'),
  ('1.8.7-p91', 'none'),
  ('1.8.6-p306', 'none'),
  ('1.8.7-p92', 'none'),
  ('1.8.6-p307', 'none'),
  ('1.8.7-p93', 'none'),
  ('1.8.6-p308', 'none'),
  ('1.8.7-p94', 'none'),
  ('1.8.6-p309', 'none'),
  ('1.8.7-p95', 'none'),
  ('1.8.6-p310', 'none'),
  ('1.8.7-p96', 'none'),
  ('1.8.6-p311', 'none'),
  ('1.8.7-p97', 'none'),
  ('1.8.6-p312', 'none'),
  ('1.8.7-p98', 'none'),
  ('1.8.6-p313', 'none'),
  ('1.8.7-p99', 'none'),
  ('1.8.6-p314', 'none'),
  ('1.8.7-p100', 'none'),
  ('1.8.6-p315', 'none'),
  ('1.8.7-p101', 'none'),
  ('1.9.1-p0', 'none'),
  ('1.8.6-p316', 'none'),
  ('1.8.7-p102', 'none'),
  ('1.8.6-p317', 'none'),
  ('1.8.7-p103', 'none'),
  ('1.8.6-p318', 'none'),
  ('1.8.7-p104', 'none'),
  ('1.8.6-p319', 'none'),
  ('1.8.7-p105', 'none'),
  ('1.8.6-p320', 'none'),
  ('1.8.7-p106', 'none'),
  ('1.8.6-p321', 'none'),
  ('1.8.7-p107', 'none'),
  ('1.8.6-p322', 'none'),
  ('1.8.7-p108', 'none'),
  ('1.8.6-p323', 'none'),
  ('1.8.7-p109', 'none'),
  ('1.8.6-p324', 'none'),
  ('1.8.7-p110', 'none'),
  ('1.8.6-p325', 'none'),
  ('1.8.7-p111', 'none'),
  ('1.8.6-p326', 'none'),
  ('1.8.7-p112', 'none'),
  ('1.8.6-p327', 'none'),
  ('1.8.7-p113', 'none'),
  ('1.8.6-p328', 'none'),
  ('1.8.7-p114', 'none'),
  ('1.8.6-p329', 'none'),
  ('1.8.7-p115', 'none'),
  ('1.8.6-p330', 'none'),
  ('1.8.7-p116', 'none'),
  ('1.8.6-p331', 'none'),
  ('1.8.7-p117', 'none'),
  ('1.8.6-p332', 'none'),
  ('1.8.7-p118', 'none'),
  ('1.3.1a-990201', 'none'),
  ('1.8.6-p333', 'none'),
  ('1.8.7-p119', 'none'),
  ('1.8.6-p334', 'none'),
  ('1.8.7-p120', 'none'),
  ('1.8.6-p335', 'none'),
  ('1.8.7-p121', 'none'),
  ('1.8.6-p336', 'none'),
  ('1.8.7-p122', 'none'),
  ('1.8.6-p337', 'none'),
  ('1.8.7-p123', 'none'),
  ('1.8.6-p338', 'none'),
  ('1.8.7-p124', 'none'),
  ('1.8.6-p339', 'none'),
  ('1.8.7-p125', 'none'),
  ('1.8.6-p340', 'none'),
  ('1.8.7-p126', 'none'),
  ('1.8.6-p341', 'none'),
  ('1.8.7-p127', 'none'),
  ('1.8.7-p128', 'none'),
  ('1.8.6-p342', 'none'),
  ('1.8.7-p129', 'none'),
  ('1.8.6-p343', 'none'),
  ('1.8.7-p130', 'none'),
  ('1.8.6-p344', 'none'),
  ('1.8.7-p131', 'none'),
  ('1.8.6-p345', 'none'),
  ('1.8.7-p132', 'none'),
  ('1.8.6-p346', 'none'),
  ('1.8.7-p133', 'none'),
  ('1.8.6-p347', 'none'),
  ('1.8.7-p134', 'none'),
  ('1.8.6-p348', 'none'),
  ('1.8.7-p135', 'none'),
  ('1.8.6-p349', 'none'),
  ('1.8.7-p136', 'none'),
  ('1.8.7-p137', 'none'),
  ('1.8.6-p350', 'none'),
  ('1.8.7-p138', 'none'),
  ('1.8.6-p351', 'none'),
  ('1.8.7-p139', 'none'),
  ('1.8.6-p352', 'none'),
  ('1.8.7-p141', 'none'),
  ('1.8.6-p353', 'none'),
  ('1.8.7-p142', 'none'),
  ('1.8.6-p354', 'none'),
  ('1.8.7-p143', 'none'),
  ('1.8.6-p355', 'none'),
  ('1.8.7-p144', 'none'),
  ('1.8.6-p356', 'none'),
  ('1.8.7-p145', 'none'),
  ('1.8.6-p357', 'none'),
  ('1.8.7-p146', 'none'),
  ('1.8.6-p358', 'none'),
  ('1.8.7-p147', 'none'),
  ('1.8.6-p359', 'none'),
  ('1.8.7-p148', 'none'),
  ('1.8.6-p360', 'none'),
  ('1.8.7-p149', 'none'),
  ('1.8.6-p361', 'none'),
  ('1.8.7-p150', 'none'),
  ('1.8.6-p362', 'none'),
  ('1.8.6-p363', 'none'),
  ('1.8.7-p151', 'none'),
  ('1.8.6-p364', 'none'),
  ('1.8.7-p152', 'none'),
  ('1.8.6-p365', 'none'),
  ('1.8.7-p153', 'none'),
  ('1.8.6-p366', 'none'),
  ('1.8.7-p154', 'none'),
  ('1.8.6-p367', 'none'),
  ('1.8.7-p155', 'none'),
  ('1.8.7-p156', 'none'),
  ('1.8.7-p157', 'none'),
  ('1.8.7-p158', 'none'),
  ('1.8.7-p159', 'none'),
  ('1.8.6-p368', 'none'),
  ('1.8.7-p160', 'none'),
  ('1.9.1-p126', 'none'),
  ('1.9.1-p127', 'none'),
  ('1.9.1-p128', 'none'),
  ('1.9.1-p129', 'none'),
  ('1.8.7-p161', 'none'),
  ('1.8.7-p162', 'none'),
  ('1.8.7-p163', 'none'),
  ('1.8.7-p164', 'none'),
  ('1.8.7-p165', 'none'),
  ('1.8.7-p166', 'none'),
  ('1.8.7-p167', 'none'),
  ('1.8.7-p168', 'none'),
  ('1.8.7-p169', 'none'),
  ('1.8.7-p170', 'none'),
  ('1.8.7-p171', 'none'),
  ('1.8.7-p172', 'none'),
  ('1.8.7-p173', 'none'),
  ('1.8.6-p369', 'none'),
  ('1.8.7-p174', 'none'),
  ('1.8.7-p175', 'none'),
  ('1.8.7-p176', 'none'),
  ('1.8.7-p177', 'none'),
  ('1.8.7-p178', 'none'),
  ('1.8.7-p179', 'none'),
  ('1.8.7-p180', 'none'),
  ('1.8.7-p181', 'none'),
  ('1.8.7-p182', 'none'),
  ('1.8.7-p183', 'none'),
  ('1.8.7-p184', 'none'),
  ('1.8.7-p185', 'none'),
  ('1.9.1-p243', 'none'),
  ('1.9.2-preview1', 'none'),
  ('1.8.7-p187', 'none'),
  ('1.8.6-p381', 'none'),
  ('1.8.7-p188', 'none'),
  ('1.8.7-p189', 'none'),
  ('1.8.7-p190', 'none'),
  ('1.8.6-p383', 'none'),
  ('1.9.2-preview2', 'none'),
  ('1.9.1-p376', 'none'),
  ('1.8.7-p248', 'none'),
  ('1.8.7-p249', 'none'),
  ('1.9.1-p378', 'none'),
  ('1.8.6-p388', 'none'),
  ('1.8.6-p398', 'none'),
  ('1.8.6-p399', 'none'),
  ('1.9.2-preview3', 'none'),
  ('1.8.7-p297', 'none'),
  ('1.8.7-p299', 'none'),
  ('1.9.1-p429', 'none'),
  ('1.9.2-rc1', 'none'),
  ('1.9.2-rc2', 'none'),
  ('1.9.1-p430', 'none'),
  ('1.8.7-p301', 'none'),
  ('1.8.7-p302', 'none'),
  ('1.9.2-p0', 'none'),
  ('1.8.6-p420', 'none'),
  ('1.8.7-p330', 'none'),
  ('1.9.2-p136', 'none'),
  ('1.9.1-p431', 'none'),
  ('1.9.2-p180', 'none'),
  ('1.8.7-p334', 'none'),
  ('1.8.7-p352', 'none'),
  ('1.9.2-p290', 'none'),
  ('1.9.3-preview1', 'none'),
  ('1.9.3-rc1', 'none'),
  ('1.9.3-p0', 'none'),
  ('1.8.7-p357', 'none'),
  ('1.8.7-p358', 'none'),
  ('1.9.3-p125', 'none'),
  ('1.9.2-p381', 'none'),
  ('1.9.2-p318', 'none'),
  ('1.9.3-p194', 'none'),
  ('1.9.3-p195', 'none'),
  ('1.9.2-p320', 'none'),
  ('1.8.7-p369', 'none'),
  ('1.8.7-p370', 'none'),
  ('1.8.7-p371', 'none'),
  ('1.9.3-p283', 'none'),
  ('1.9.3-p284', 'none'),
  ('1.9.3-p286', 'none'),
  ('2.0.0-preview1', 'none'),
  ('1.9.3-p326', 'none'),
  ('1.9.3-p327', 'none'),
  ('2.0.0-preview2', 'none'),
  ('1.9.3-p360', 'none'),
  ('1.9.3-p361', 'none'),
  ('1.9.3-p362', 'none'),
  ('2.0.0-rc1', 'none'),
  ('1.9.3-p374', 'none'),
  ('1.9.3-p383', 'none'),
  ('1.9.3-p384', 'none'),
  ('1.9.3-p385', 'none'),
  ('2.0.0-rc2', 'none'),
  ('1.9.3-p392', 'none'),
  ('2.0.0-p0', 'none'),
  ('2.0.0-p195', 'none'),
  ('1.9.3-p426', 'none'),
  ('1.9.3-p429', 'none'),
  ('2.0.0-p247', 'none'),
  ('1.9.3-p448', 'none'),
  ('1.8.7-p373', 'none'),
  ('1.8.7-p374', 'none'),
  ('2.1.0-preview1', 'none'),
  ('1.9.3-p483', 'none'),
  ('2.0.0-p352', 'none'),
  ('2.0.0-p353', 'none'),
  ('1.9.3-p484', 'none'),
  ('2.1.0-preview2', 'none'),
  ('2.1.0-rc1', 'none'),
  ('2.1.0', 'none'),
  ('1.9.3-p545', 'none'),
  ('2.1.1', 'none'),
  ('2.0.0-p451', 'none'),
  ('2.1.2', 'none'),
  ('2.0.0-p481', 'none'),
  ('1.9.3-p547', 'none'),
  ('2.2.0-preview1', 'none'),
  ('2.0.0-p576', 'none'),
  ('2.1.3', 'none'),
  ('1.9.3-p550', 'none'),
  ('2.1.4', 'none'),
  ('2.0.0-p594', 'none'),
  ('2.1.5', 'none'),
  ('1.9.3-p551', 'none'),
  ('2.0.0-p598', 'none'),
  ('2.2.0-preview2', 'none'),
  ('2.2.0-rc1', 'none'),
  ('2.2.0', 'none'),
  ('2.0.0-p643', 'none'),
  ('2.2.1', 'none'),
  ('2.2.2', 'none'),
  ('2.1.6', 'none'),
  ('2.0.0-p645', 'none'),
  ('2.0.0-p647', 'none'),
  ('2.1.7', 'none'),
  ('2.2.3', 'none'),
  ('2.3.0-preview1', 'none'),
  ('2.3.0-preview2', 'none'),
  ('2.2.4', 'none'),
  ('2.1.8', 'none'),
  ('2.0.0-p648', 'none'),
  ('2.3.0', 'none'),
  ('2.1.9', 'none'),
  ('2.1.10', 'none'),
  ('2.3.1', 'none'),
  ('2.2.5', 'none'),
  ('2.4.0-preview1', 'none'),
  ('2.4.0-preview2', 'none'),
  ('2.4.0-preview3', 'none'),
  ('2.3.2', 'none'),
  ('2.2.6', 'none'),
  ('2.3.3', 'none'),
  ('2.4.0-rc1', 'none'),
  ('2.4.0', 'none'),
  ('2.4.1', 'none'),
  ('2.2.7', 'none'),
  ('2.3.4', 'none'),
  ('2.4.2', 'none'),
  ('2.3.5', 'none'),
  ('2.2.8', 'none'),
  ('2.5.0-preview1', 'none'),
  ('2.5.0-rc1', 'none'),
  ('2.4.3', 'none'),
  ('2.2.9', 'none'),
  ('2.3.6', 'none'),
  ('2.5.0', 'none'),
  ('2.6.0-preview1', 'none'),
  ('2.4.4', 'none'),
  ('2.2.10', 'none'),
  ('2.3.7', 'none'),
  ('2.5.1', 'none'),
  ('2.6.0-preview2', 'none'),
  ('2.5.2', 'none'),
  ('2.3.8', 'none'),
  ('2.4.5', 'none'),
  ('2.5.3', 'none'),
  ('2.6.0-preview3', 'none'),
  ('2.6.0-rc1', 'none'),
  ('2.6.0-rc2', 'none'),
  ('2.6.0', 'none'),
  ('2.6.1', 'none'),
  ('2.6.2', 'none'),
  ('2.5.4', 'none'),
  ('2.5.5', 'none'),
  ('2.4.6', 'none'),
  ('2.6.3', 'none'),
  ('2.7.0-preview1', 'none'),
  ('2.4.7', 'none'),
  ('2.5.6', 'none'),
  ('2.6.4', 'none'),
  ('2.6.5', 'none'),
  ('2.5.7', 'none'),
  ('2.4.8', 'none'),
  ('2.4.9', 'none'),
  ('2.7.0-preview2', 'none'),
  ('2.7.0-preview3', 'none'),
  ('2.7.0-rc1', 'none'),
  ('2.7.0-rc2', 'none'),
  ('2.7.0', 'none'),
  ('2.7.1', 'none'),
  ('2.6.6', 'none'),
  ('2.4.10', 'none'),
  ('2.5.8', 'none'),
  ('3.0.0-preview1', 'none'),
  ('2.7.2', 'none'),
  ('3.0.0-preview2', 'none'),
  ('3.0.0-rc1', 'none'),
  ('3.0.0-rc2', 'none'),
  ('3.0.0', 'none'),
  ('2.5.9', 'none'),
  ('2.6.7', 'none'),
  ('3.0.1', 'none'),
  ('2.7.3', 'none'),
  ('2.7.4', 'none'),
  ('3.0.2', 'none'),
  ('2.6.8', 'none'),
  ('3.1.0-preview1', 'none'),
  ('3.0.3', 'none'),
  ('2.7.5', 'none'),
  ('2.6.9', 'none'),
  ('3.1.0', 'none'),
  ('3.1.1', 'none'),
  ('3.2.0-preview1', 'none'),
  ('3.0.4', 'none'),
  ('3.1.2', 'none'),
  ('2.7.6', 'none'),
  ('2.6.10', 'none'),
  ('3.2.0-preview2', 'none'),
  ('3.2.0-preview3', 'none'),
  ('3.0.5', 'none'),
  ('3.1.3', 'none'),
  ('2.7.7', 'none'),
  ('3.2.0-rc1', 'none'),
  ('3.2.0', 'none'),
  ('3.2.1', 'none'),
  ('3.1.4', 'none'),
  ('3.2.2', 'none'),
  ('2.7.8', 'none'),
  ('3.0.6', 'none'),
  ('3.3.0-preview1', 'none'),
  ('3.3.0-preview2', 'none'),
  ('3.3.0-preview3', 'none'),
  ('3.3.0-rc1', 'none'),
  ('3.3.0', 'none'),
  ('3.2.3', 'none'),
  ('3.2.4', 'none'),
  ('3.3.1', 'none'),
  ('3.1.5', 'none'),
  ('3.0.7', 'none'),
  ('3.4.0-preview1', 'none'),
  ('3.1.6', 'none'),
  ('3.3.2', 'none'),
  ('3.3.3', 'none'),
  ('3.3.4', 'none'),
  ('3.2.5', 'none'),
  ('3.3.5', 'P'),
  ('3.4.0-preview2', 'none'),
  ('3.2.6', 'none'),
  ('3.3.6', 'P'),
  ('3.4.0-rc1', 'none'),
  ('3.4.0', 'none'),
  ('3.4.1', 'none'),
  ('3.3.7', 'P'),
  ('3.2.7', 'none'),
  ('3.4.2', 'none'),
  ('3.2.8', 'none'),
  ('3.1.7', 'none'),
  ('3.3.8', 'none'),
  ('3.4.3', 'none'),
  ('3.5.0-preview1', 'none'),
  ('3.4.4', 'none'),
  ('3.4.5', 'none'),
  ('3.2.9', 'none'),
  ('3.3.9', 'none'),
  ('3.4.6', 'none'),
  ('3.4.7', 'none'),
  ('3.3.10', 'none'),
  ('4.0.0-preview2', 'none'),
  ('3.4.8', 'none'),
  ('4.0.0-preview3', 'none'),
  ('4.0.0', 'none'),
  ('4.0.1', 'none'),
  ('3.2.10', 'none'),
  ('3.4.9', 'none'),
  ('4.0.2', 'none'),
  ('3.3.11', 'none'),
  ('3.2.11', 'none'),
  ('4.0.3', 'none'),
  ('4.0.4', 'none'),
  ('4.0.5', 'none'),
  ('3.4.10', 'none'),
  ('4.0.6', 'none'),
  ('3.3.12', 'none'),
  ('4.0.7', 'none'),
  ('3.4.11', 'none'),
  ('4.1.0-preview1', 'none'),
];

/// The compiled parser grammar of one paired release.
ParserGrammar? parserGrammarForRelease(String release) {
  return switch (release) {
    '0.49' || '0.50' => _parserGrammarA553514a03dd(),
    '3.3.5' || '3.3.6' || '3.3.7' => _parserGrammar61144adc1177(),
    _ => null,
  };
}

/// The deduplicated class of one paired release.
String? parserGrammarClassForRelease(String release) {
  return switch (release) {
    '0.49' || '0.50' => 'g_a553514a03dd',
    '3.3.5' || '3.3.6' || '3.3.7' => 'g_61144adc1177',
    _ => null,
  };
}

/// The unversioned legacy grammar (not reachable by release).
ParserGrammar unversionedParserGrammar() => _parserGrammarLegacy();

ParserGrammar _parserGrammarLegacy() => ParserGrammar(
      version: 1,
      rules: [
        GrammarRule(
            name: "program",
            body:
                Repetition(element: RuleReference("statement", isToken: false)),
            lineNumber: 27),
        GrammarRule(
            name: "statement",
            body: Alternation(choices: [
              RuleReference("endless_def_statement", isToken: false),
              RuleReference("def_statement", isToken: false),
              RuleReference("class_statement", isToken: false),
              RuleReference("module_statement", isToken: false),
              RuleReference("if_statement", isToken: false),
              RuleReference("unless_statement", isToken: false),
              RuleReference("while_statement", isToken: false),
              RuleReference("until_statement", isToken: false),
              RuleReference("for_statement", isToken: false),
              RuleReference("case_statement", isToken: false),
              RuleReference("begin_statement", isToken: false),
              Sequence(elements: [
                RuleReference("return_statement", isToken: false),
                NegativeLookahead(element: Literal("if_modifier")),
                NegativeLookahead(element: Literal("unless_modifier")),
                NegativeLookahead(element: Literal("while_modifier")),
                NegativeLookahead(element: Literal("until_modifier"))
              ]),
              Sequence(elements: [
                RuleReference("break_statement", isToken: false),
                NegativeLookahead(element: Literal("if_modifier")),
                NegativeLookahead(element: Literal("unless_modifier")),
                NegativeLookahead(element: Literal("while_modifier")),
                NegativeLookahead(element: Literal("until_modifier"))
              ]),
              Sequence(elements: [
                RuleReference("next_statement", isToken: false),
                NegativeLookahead(element: Literal("if_modifier")),
                NegativeLookahead(element: Literal("unless_modifier")),
                NegativeLookahead(element: Literal("while_modifier")),
                NegativeLookahead(element: Literal("until_modifier"))
              ]),
              RuleReference("redo_statement", isToken: false),
              RuleReference("retry_statement", isToken: false),
              RuleReference("yield_statement", isToken: false),
              RuleReference("alias_statement", isToken: false),
              RuleReference("undef_statement", isToken: false),
              RuleReference("multi_assignment", isToken: false),
              RuleReference("modifier_statement", isToken: false),
              RuleReference("rightward_assignment", isToken: false),
              RuleReference("index_assignment", isToken: false),
              RuleReference("assignment", isToken: false),
              RuleReference("defined_expression", isToken: false),
              RuleReference("method_with_block", isToken: false),
              Sequence(elements: [
                RuleReference("method_call", isToken: false),
                NegativeLookahead(element: Literal("+")),
                NegativeLookahead(element: Literal("-")),
                NegativeLookahead(
                    element: RuleReference("STAR", isToken: true)),
                NegativeLookahead(
                    element: RuleReference("SLASH", isToken: true)),
                NegativeLookahead(element: Literal("<<")),
                NegativeLookahead(element: Literal("==")),
                NegativeLookahead(element: Literal("!=")),
                NegativeLookahead(element: Literal("<=")),
                NegativeLookahead(element: Literal(">=")),
                NegativeLookahead(element: Literal("<")),
                NegativeLookahead(element: Literal(">")),
                NegativeLookahead(element: Literal("&&")),
                NegativeLookahead(element: Literal("||")),
                NegativeLookahead(element: Literal("and")),
                NegativeLookahead(element: Literal("or")),
                NegativeLookahead(element: Literal("...")),
                NegativeLookahead(element: Literal("..")),
                NegativeLookahead(element: Literal("?"))
              ]),
              RuleReference("method_call_no_paren", isToken: false),
              RuleReference("expression_stmt", isToken: false)
            ]),
            lineNumber: 28),
        GrammarRule(
            name: "multi_assignment",
            body: Sequence(elements: [
              RuleReference("mlhs_target", isToken: false),
              RuleReference("COMMA", isToken: true),
              RuleReference("mlhs_target", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("COMMA", isToken: true),
                RuleReference("mlhs_target", isToken: false)
              ])),
              RuleReference("EQUALS", isToken: true),
              RuleReference("expression", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("COMMA", isToken: true),
                RuleReference("expression", isToken: false)
              ]))
            ]),
            lineNumber: 87),
        GrammarRule(
            name: "mlhs_target",
            body: Sequence(elements: [
              Optional(element: Literal("*")),
              RuleReference("NAME", isToken: true)
            ]),
            lineNumber: 88),
        GrammarRule(
            name: "modifier_statement",
            body: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("return_statement", isToken: false),
                RuleReference("break_statement", isToken: false),
                RuleReference("next_statement", isToken: false),
                RuleReference("assignment", isToken: false),
                RuleReference("method_call_no_paren", isToken: false),
                Sequence(elements: [
                  RuleReference("method_call", isToken: false),
                  NegativeLookahead(element: Literal("+")),
                  NegativeLookahead(element: Literal("-")),
                  NegativeLookahead(
                      element: RuleReference("STAR", isToken: true)),
                  NegativeLookahead(
                      element: RuleReference("SLASH", isToken: true)),
                  NegativeLookahead(element: Literal("<<")),
                  NegativeLookahead(element: Literal("==")),
                  NegativeLookahead(element: Literal("!=")),
                  NegativeLookahead(element: Literal("<=")),
                  NegativeLookahead(element: Literal(">=")),
                  NegativeLookahead(element: Literal("<")),
                  NegativeLookahead(element: Literal(">")),
                  NegativeLookahead(element: Literal("&&")),
                  NegativeLookahead(element: Literal("||")),
                  NegativeLookahead(element: Literal("and")),
                  NegativeLookahead(element: Literal("or")),
                  NegativeLookahead(element: Literal("...")),
                  NegativeLookahead(element: Literal("..")),
                  NegativeLookahead(element: Literal("?"))
                ]),
                RuleReference("expression_stmt", isToken: false)
              ])),
              Group(
                  element: Alternation(choices: [
                Literal("if_modifier"),
                Literal("unless_modifier"),
                Literal("while_modifier"),
                Literal("until_modifier")
              ])),
              RuleReference("expression", isToken: false)
            ]),
            lineNumber: 124),
        GrammarRule(
            name: "def_statement",
            body: Sequence(elements: [
              Literal("def"),
              Optional(element: RuleReference("def_receiver", isToken: false)),
              RuleReference("NAME", isToken: true),
              Optional(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("( line start")),
                RuleReference("LPAREN", isToken: true),
                Optional(element: RuleReference("params", isToken: false)),
                RuleReference("RPAREN", isToken: true)
              ])),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("rescue")),
                NegativeLookahead(element: Literal("ensure")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Repetition(
                  element: RuleReference("rescue_clause", isToken: false)),
              Optional(element: RuleReference("ensure_clause", isToken: false)),
              Literal("end")
            ]),
            lineNumber: 148),
        GrammarRule(
            name: "def_receiver",
            body: Sequence(elements: [
              RuleReference("singleton_receiver", isToken: false),
              Literal(".")
            ]),
            lineNumber: 154),
        GrammarRule(
            name: "endless_def_statement",
            body: Sequence(elements: [
              Literal("def"),
              Optional(element: RuleReference("def_receiver", isToken: false)),
              RuleReference("NAME", isToken: true),
              Optional(
                  element: Sequence(elements: [
                RuleReference("LPAREN", isToken: true),
                Optional(element: RuleReference("params", isToken: false)),
                RuleReference("RPAREN", isToken: true)
              ])),
              RuleReference("EQUALS", isToken: true),
              RuleReference("expression", isToken: false)
            ]),
            lineNumber: 163),
        GrammarRule(
            name: "class_statement",
            body: Alternation(choices: [
              Sequence(elements: [
                Literal("class"),
                Literal("<<"),
                RuleReference("singleton_receiver", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  NegativeLookahead(element: Literal("end")),
                  RuleReference("statement", isToken: false)
                ])),
                Literal("end")
              ]),
              Sequence(elements: [
                Literal("class"),
                RuleReference("NAME", isToken: true),
                Optional(
                    element: Sequence(elements: [
                  Literal("<"),
                  RuleReference("NAME", isToken: true)
                ])),
                Repetition(
                    element: Sequence(elements: [
                  NegativeLookahead(element: Literal("end")),
                  RuleReference("statement", isToken: false)
                ])),
                Literal("end")
              ])
            ]),
            lineNumber: 184),
        GrammarRule(
            name: "singleton_receiver",
            body: Alternation(choices: [
              Literal("self"),
              RuleReference("NAME", isToken: true)
            ]),
            lineNumber: 186),
        GrammarRule(
            name: "module_statement",
            body: Sequence(elements: [
              Literal("module"),
              RuleReference("NAME", isToken: true),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Literal("end")
            ]),
            lineNumber: 187),
        GrammarRule(
            name: "method_with_block",
            body: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("NAME", isToken: true),
                RuleReference("KEYWORD", isToken: true)
              ])),
              Optional(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("( line start")),
                RuleReference("LPAREN", isToken: true),
                Optional(
                    element: Sequence(elements: [
                  RuleReference("expression", isToken: false),
                  Repetition(
                      element: Sequence(elements: [
                    RuleReference("COMMA", isToken: true),
                    RuleReference("expression", isToken: false)
                  ]))
                ])),
                RuleReference("RPAREN", isToken: true)
              ])),
              RuleReference("block", isToken: false)
            ]),
            lineNumber: 189),
        GrammarRule(
            name: "block",
            body: Alternation(choices: [
              RuleReference("do_block", isToken: false),
              RuleReference("brace_block", isToken: false)
            ]),
            lineNumber: 190),
        GrammarRule(
            name: "do_block",
            body: Sequence(elements: [
              Literal("do"),
              Optional(element: RuleReference("block_params", isToken: false)),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Literal("end")
            ]),
            lineNumber: 191),
        GrammarRule(
            name: "brace_block",
            body: Sequence(elements: [
              RuleReference("LBRACE", isToken: true),
              Optional(element: RuleReference("block_params", isToken: false)),
              Repetition(element: RuleReference("statement", isToken: false)),
              RuleReference("RBRACE", isToken: true)
            ]),
            lineNumber: 192),
        GrammarRule(
            name: "block_params",
            body: Sequence(elements: [
              Literal("|"),
              RuleReference("NAME", isToken: true),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("COMMA", isToken: true),
                RuleReference("NAME", isToken: true)
              ])),
              Optional(
                  element: Sequence(elements: [
                Literal(";"),
                RuleReference("NAME", isToken: true),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("NAME", isToken: true)
                ]))
              ])),
              Literal("|")
            ]),
            lineNumber: 202),
        GrammarRule(
            name: "return_statement",
            body: Sequence(elements: [
              Literal("return"),
              Group(
                  element: Alternation(choices: [
                Literal(";"),
                Optional(element: RuleReference("expression", isToken: false))
              ]))
            ]),
            lineNumber: 209),
        GrammarRule(
            name: "break_statement",
            body: Sequence(elements: [
              Literal("break"),
              Group(
                  element: Alternation(choices: [
                Literal(";"),
                Optional(element: RuleReference("expression", isToken: false))
              ]))
            ]),
            lineNumber: 210),
        GrammarRule(
            name: "next_statement",
            body: Sequence(elements: [
              Literal("next"),
              Group(
                  element: Alternation(choices: [
                Literal(";"),
                Optional(element: RuleReference("expression", isToken: false))
              ]))
            ]),
            lineNumber: 211),
        GrammarRule(
            name: "redo_statement", body: Literal("redo"), lineNumber: 215),
        GrammarRule(
            name: "retry_statement", body: Literal("retry"), lineNumber: 219),
        GrammarRule(
            name: "alias_statement",
            body: Sequence(elements: [
              Literal("alias"),
              RuleReference("NAME", isToken: true),
              RuleReference("NAME", isToken: true)
            ]),
            lineNumber: 230),
        GrammarRule(
            name: "undef_statement",
            body: Sequence(elements: [
              Literal("undef"),
              RuleReference("NAME", isToken: true)
            ]),
            lineNumber: 242),
        GrammarRule(
            name: "yield_statement",
            body: Sequence(elements: [
              Literal("yield"),
              Group(
                  element: Alternation(choices: [
                Literal(";"),
                Optional(element: RuleReference("yield_args", isToken: false))
              ]))
            ]),
            lineNumber: 264),
        GrammarRule(
            name: "yield_args",
            body: Alternation(choices: [
              Sequence(elements: [
                RuleReference("LPAREN", isToken: true),
                Optional(
                    element: Sequence(elements: [
                  RuleReference("call_arg", isToken: false),
                  Repetition(
                      element: Sequence(elements: [
                    RuleReference("COMMA", isToken: true),
                    RuleReference("call_arg", isToken: false)
                  ]))
                ])),
                RuleReference("RPAREN", isToken: true)
              ]),
              Sequence(elements: [
                RuleReference("call_arg", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("call_arg", isToken: false)
                ]))
              ])
            ]),
            lineNumber: 265),
        GrammarRule(
            name: "super_args",
            body: Alternation(choices: [
              Sequence(elements: [
                RuleReference("LPAREN", isToken: true),
                Optional(
                    element: Sequence(elements: [
                  RuleReference("call_arg", isToken: false),
                  Repetition(
                      element: Sequence(elements: [
                    RuleReference("COMMA", isToken: true),
                    RuleReference("call_arg", isToken: false)
                  ]))
                ])),
                RuleReference("RPAREN", isToken: true)
              ]),
              Sequence(elements: [
                RuleReference("call_arg", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("call_arg", isToken: false)
                ]))
              ])
            ]),
            lineNumber: 292),
        GrammarRule(
            name: "params",
            body: Alternation(choices: [
              Literal("..."),
              Sequence(elements: [
                RuleReference("param", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("param", isToken: false)
                ]))
              ])
            ]),
            lineNumber: 321),
        GrammarRule(
            name: "param",
            body: Sequence(elements: [
              Optional(
                  element: Alternation(choices: [Literal("*"), Literal("**")])),
              RuleReference("NAME", isToken: true),
              Optional(
                  element: Alternation(choices: [
                Sequence(elements: [
                  RuleReference("COLON", isToken: true),
                  Optional(element: RuleReference("expression", isToken: false))
                ]),
                Sequence(elements: [
                  RuleReference("EQUALS", isToken: true),
                  RuleReference("expression", isToken: false)
                ])
              ]))
            ]),
            lineNumber: 366),
        GrammarRule(
            name: "if_statement",
            body: Sequence(elements: [
              Literal("if"),
              RuleReference("expression", isToken: false),
              Optional(element: Literal("then")),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("else")),
                NegativeLookahead(element: Literal("elsif")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Repetition(
                  element: RuleReference("elsif_clause", isToken: false)),
              Optional(element: RuleReference("else_clause", isToken: false)),
              Literal("end")
            ]),
            lineNumber: 370),
        GrammarRule(
            name: "elsif_clause",
            body: Sequence(elements: [
              Literal("elsif"),
              RuleReference("expression", isToken: false),
              Optional(element: Literal("then")),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("else")),
                NegativeLookahead(element: Literal("elsif")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ]))
            ]),
            lineNumber: 371),
        GrammarRule(
            name: "else_clause",
            body: Sequence(elements: [
              Literal("else"),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ]))
            ]),
            lineNumber: 372),
        GrammarRule(
            name: "unless_statement",
            body: Sequence(elements: [
              Literal("unless"),
              RuleReference("expression", isToken: false),
              Optional(element: Literal("then")),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("else")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Optional(element: RuleReference("else_clause", isToken: false)),
              Literal("end")
            ]),
            lineNumber: 373),
        GrammarRule(
            name: "while_statement",
            body: Sequence(elements: [
              Literal("while"),
              RuleReference("expression", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Literal("end")
            ]),
            lineNumber: 374),
        GrammarRule(
            name: "until_statement",
            body: Sequence(elements: [
              Literal("until"),
              RuleReference("expression", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Literal("end")
            ]),
            lineNumber: 375),
        GrammarRule(
            name: "for_statement",
            body: Sequence(elements: [
              Literal("for"),
              RuleReference("NAME", isToken: true),
              Literal("in"),
              RuleReference("expression", isToken: false),
              Optional(element: Literal("do")),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Literal("end")
            ]),
            lineNumber: 383),
        GrammarRule(
            name: "case_statement",
            body: Sequence(elements: [
              Literal("case"),
              RuleReference("expression", isToken: false),
              Repetition(
                  element: Alternation(choices: [
                RuleReference("when_clause", isToken: false),
                RuleReference("in_clause", isToken: false)
              ])),
              Optional(element: RuleReference("else_clause", isToken: false)),
              Literal("end")
            ]),
            lineNumber: 406),
        GrammarRule(
            name: "when_clause",
            body: Sequence(elements: [
              Literal("when"),
              RuleReference("expression", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("COMMA", isToken: true),
                RuleReference("expression", isToken: false)
              ])),
              Optional(element: Literal("then")),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("when")),
                NegativeLookahead(element: Literal("in")),
                NegativeLookahead(element: Literal("else")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ]))
            ]),
            lineNumber: 407),
        GrammarRule(
            name: "in_clause",
            body: Sequence(elements: [
              Literal("in"),
              RuleReference("pattern", isToken: false),
              Optional(element: Literal("then")),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("when")),
                NegativeLookahead(element: Literal("in")),
                NegativeLookahead(element: Literal("else")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ]))
            ]),
            lineNumber: 429),
        GrammarRule(
            name: "pattern",
            body: Alternation(choices: [
              RuleReference("array_pattern", isToken: false),
              RuleReference("hash_pattern", isToken: false),
              RuleReference("class_pattern", isToken: false),
              RuleReference("pin_pattern", isToken: false),
              RuleReference("literal_pattern", isToken: false),
              RuleReference("binding_pattern", isToken: false)
            ]),
            lineNumber: 430),
        GrammarRule(
            name: "literal_pattern",
            body: Alternation(choices: [
              RuleReference("NUMBER", isToken: true),
              RuleReference("STRING", isToken: true),
              RuleReference("symbol_literal", isToken: false),
              RuleReference("KEYWORD", isToken: true)
            ]),
            lineNumber: 431),
        GrammarRule(
            name: "binding_pattern",
            body: RuleReference("NAME", isToken: true),
            lineNumber: 432),
        GrammarRule(
            name: "array_pattern",
            body: Sequence(elements: [
              RuleReference("LBRACKET", isToken: true),
              Optional(
                  element: Sequence(elements: [
                Group(
                    element: Alternation(choices: [
                  RuleReference("splat_pattern", isToken: false),
                  RuleReference("pattern", isToken: false)
                ])),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  Group(
                      element: Alternation(choices: [
                    RuleReference("splat_pattern", isToken: false),
                    RuleReference("pattern", isToken: false)
                  ]))
                ]))
              ])),
              RuleReference("RBRACKET", isToken: true)
            ]),
            lineNumber: 433),
        GrammarRule(
            name: "hash_pattern",
            body: Sequence(elements: [
              RuleReference("LBRACE", isToken: true),
              Optional(
                  element: Sequence(elements: [
                RuleReference("hash_pattern_pair", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("hash_pattern_pair", isToken: false)
                ]))
              ])),
              RuleReference("RBRACE", isToken: true)
            ]),
            lineNumber: 434),
        GrammarRule(
            name: "hash_pattern_pair",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              RuleReference("COLON", isToken: true),
              Optional(element: RuleReference("pattern", isToken: false))
            ]),
            lineNumber: 435),
        GrammarRule(
            name: "splat_pattern",
            body: Sequence(elements: [
              Literal("*"),
              Optional(element: RuleReference("NAME", isToken: true))
            ]),
            lineNumber: 442),
        GrammarRule(
            name: "pin_pattern",
            body: Sequence(
                elements: [Literal("^"), RuleReference("NAME", isToken: true)]),
            lineNumber: 447),
        GrammarRule(
            name: "class_pattern",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              RuleReference("LPAREN", isToken: true),
              Optional(
                  element: Sequence(elements: [
                RuleReference("pattern", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("pattern", isToken: false)
                ]))
              ])),
              RuleReference("RPAREN", isToken: true)
            ]),
            lineNumber: 453),
        GrammarRule(
            name: "begin_statement",
            body: Sequence(elements: [
              Literal("begin"),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("rescue")),
                NegativeLookahead(element: Literal("ensure")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ])),
              Repetition(
                  element: RuleReference("rescue_clause", isToken: false)),
              Optional(element: RuleReference("ensure_clause", isToken: false)),
              Literal("end")
            ]),
            lineNumber: 474),
        GrammarRule(
            name: "rescue_clause",
            body: Sequence(elements: [
              Literal("rescue"),
              Optional(
                  element: Alternation(choices: [
                Sequence(elements: [
                  Literal("=>"),
                  RuleReference("NAME", isToken: true)
                ]),
                Sequence(elements: [
                  RuleReference("exception_list", isToken: false),
                  Group(
                      element: Alternation(choices: [
                    Sequence(elements: [
                      Literal("=>"),
                      RuleReference("NAME", isToken: true)
                    ]),
                    Literal(";")
                  ]))
                ]),
                Literal(";")
              ])),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("rescue")),
                NegativeLookahead(element: Literal("ensure")),
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ]))
            ]),
            lineNumber: 494),
        GrammarRule(
            name: "exception_list",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("COMMA", isToken: true),
                RuleReference("NAME", isToken: true)
              ]))
            ]),
            lineNumber: 495),
        GrammarRule(
            name: "ensure_clause",
            body: Sequence(elements: [
              Literal("ensure"),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("end")),
                RuleReference("statement", isToken: false)
              ]))
            ]),
            lineNumber: 496),
        GrammarRule(
            name: "index_write_receiver_postfix",
            body: Alternation(choices: [
              RuleReference("dot_call", isToken: false),
              RuleReference("scope_resolution", isToken: false),
              RuleReference("index_suffix", isToken: false)
            ]),
            lineNumber: 549),
        GrammarRule(
            name: "index_assignment",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("index_write_receiver_postfix", isToken: false),
                PositiveLookahead(
                    element: RuleReference("index_write_receiver_postfix",
                        isToken: false))
              ])),
              RuleReference("index_suffix", isToken: false),
              RuleReference("EQUALS", isToken: true),
              RuleReference("expression", isToken: false)
            ]),
            lineNumber: 550),
        GrammarRule(
            name: "assignment",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              Group(
                  element: Alternation(choices: [
                RuleReference("EQUALS", isToken: true),
                Literal("+="),
                Literal("-="),
                Literal("*="),
                Literal("/="),
                Literal("%="),
                Literal("**="),
                Literal("<<="),
                Literal(">>="),
                Literal("&="),
                Literal("|="),
                Literal("^="),
                Literal("||="),
                Literal("&&=")
              ])),
              RuleReference("expression", isToken: false)
            ]),
            lineNumber: 551),
        GrammarRule(
            name: "rightward_assignment",
            body: Sequence(elements: [
              RuleReference("expression", isToken: false),
              Literal("=>"),
              RuleReference("NAME", isToken: true)
            ]),
            lineNumber: 570),
        GrammarRule(
            name: "method_call",
            body: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("NAME", isToken: true),
                Sequence(elements: [
                  NegativeLookahead(element: Literal("super")),
                  RuleReference("KEYWORD", isToken: true)
                ])
              ])),
              NegativeLookahead(element: Literal("( line start")),
              RuleReference("LPAREN", isToken: true),
              Optional(
                  element: Sequence(elements: [
                RuleReference("call_arg", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("call_arg", isToken: false)
                ]))
              ])),
              RuleReference("RPAREN", isToken: true),
              Repetition(element: RuleReference("dot_call", isToken: false))
            ]),
            lineNumber: 591),
        GrammarRule(
            name: "dot_call",
            body: Sequence(elements: [
              Literal("."),
              Group(
                  element: Alternation(choices: [
                RuleReference("NAME", isToken: true),
                RuleReference("KEYWORD", isToken: true)
              ])),
              Optional(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("( line start")),
                RuleReference("LPAREN", isToken: true),
                Optional(
                    element: Sequence(elements: [
                  RuleReference("call_arg", isToken: false),
                  Repetition(
                      element: Sequence(elements: [
                    RuleReference("COMMA", isToken: true),
                    RuleReference("call_arg", isToken: false)
                  ]))
                ])),
                RuleReference("RPAREN", isToken: true)
              ])),
              Optional(element: RuleReference("block", isToken: false))
            ]),
            lineNumber: 592),
        GrammarRule(
            name: "scope_resolution",
            body: Sequence(elements: [
              Literal("::"),
              Group(
                  element: Alternation(choices: [
                RuleReference("NAME", isToken: true),
                RuleReference("KEYWORD", isToken: true)
              ]))
            ]),
            lineNumber: 600),
        GrammarRule(
            name: "call_arg",
            body: Alternation(choices: [
              Sequence(elements: [
                RuleReference("NAME", isToken: true),
                RuleReference("COLON", isToken: true),
                RuleReference("expression", isToken: false)
              ]),
              Sequence(elements: [
                Optional(
                    element: Alternation(
                        choices: [Literal("*"), Literal("**"), Literal("&")])),
                RuleReference("expression", isToken: false)
              ])
            ]),
            lineNumber: 655),
        GrammarRule(
            name: "method_call_no_paren",
            body: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("NAME", isToken: true),
                Sequence(elements: [
                  NegativeLookahead(element: Literal("super")),
                  RuleReference("KEYWORD", isToken: true)
                ])
              ])),
              NegativeLookahead(element: Literal("<")),
              NegativeLookahead(element: Literal(">")),
              NegativeLookahead(element: Literal("<=")),
              NegativeLookahead(element: Literal(">=")),
              NegativeLookahead(element: Literal("!=")),
              NegativeLookahead(element: Literal("&&")),
              NegativeLookahead(element: Literal("||")),
              NegativeLookahead(element: Literal("<<")),
              NegativeLookahead(element: Literal("[ line start")),
              NegativeLookahead(element: Literal("( line start")),
              NegativeLookahead(element: Literal("- line start")),
              NegativeLookahead(element: Literal("+ line start")),
              RuleReference("expression", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("COMMA", isToken: true),
                RuleReference("expression", isToken: false)
              ]))
            ]),
            lineNumber: 709),
        GrammarRule(
            name: "expression_stmt",
            body: Sequence(elements: [
              RuleReference("expression", isToken: false),
              Optional(element: Literal(";"))
            ]),
            lineNumber: 713),
        GrammarRule(
            name: "expression",
            body: RuleReference("ternary", isToken: false),
            lineNumber: 820),
        GrammarRule(
            name: "ternary",
            body: Sequence(elements: [
              RuleReference("range", isToken: false),
              Optional(
                  element: Sequence(elements: [
                Literal("?"),
                RuleReference("expression", isToken: false),
                Literal(":"),
                RuleReference("expression", isToken: false)
              ]))
            ]),
            lineNumber: 821),
        GrammarRule(
            name: "range",
            body: Alternation(choices: [
              Sequence(elements: [
                Group(
                    element:
                        Alternation(choices: [Literal("..."), Literal("..")])),
                RuleReference("logical_or", isToken: false)
              ]),
              Sequence(elements: [
                RuleReference("logical_or", isToken: false),
                Optional(
                    element: Sequence(elements: [
                  Group(
                      element: Alternation(
                          choices: [Literal("..."), Literal("..")])),
                  Optional(element: RuleReference("logical_or", isToken: false))
                ]))
              ])
            ]),
            lineNumber: 822),
        GrammarRule(
            name: "logical_or",
            body: Sequence(elements: [
              RuleReference("logical_and", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element:
                        Alternation(choices: [Literal("||"), Literal("or")])),
                RuleReference("logical_and", isToken: false)
              ]))
            ]),
            lineNumber: 823),
        GrammarRule(
            name: "logical_and",
            body: Sequence(elements: [
              RuleReference("logical_not", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element:
                        Alternation(choices: [Literal("&&"), Literal("and")])),
                RuleReference("logical_not", isToken: false)
              ]))
            ]),
            lineNumber: 824),
        GrammarRule(
            name: "logical_not",
            body: Sequence(elements: [
              Repetition(
                  element: Group(
                      element: Alternation(
                          choices: [Literal("!"), Literal("not")]))),
              RuleReference("comparison", isToken: false)
            ]),
            lineNumber: 831),
        GrammarRule(
            name: "comparison",
            body: Sequence(elements: [
              RuleReference("shift", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element: Alternation(choices: [
                  Literal("=="),
                  Literal("!="),
                  Literal("<="),
                  Literal(">="),
                  Literal("<"),
                  Literal(">")
                ])),
                RuleReference("shift", isToken: false)
              ]))
            ]),
            lineNumber: 847),
        GrammarRule(
            name: "shift",
            body: Sequence(elements: [
              RuleReference("sum", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Literal("<<"),
                RuleReference("sum", isToken: false)
              ]))
            ]),
            lineNumber: 848),
        GrammarRule(
            name: "sum",
            body: Sequence(elements: [
              RuleReference("term", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                NegativeLookahead(element: Literal("- line start")),
                NegativeLookahead(element: Literal("+ line start")),
                Group(
                    element: Alternation(choices: [
                  RuleReference("PLUS", isToken: true),
                  RuleReference("MINUS", isToken: true)
                ])),
                RuleReference("term", isToken: false)
              ]))
            ]),
            lineNumber: 853),
        GrammarRule(
            name: "term",
            body: Sequence(elements: [
              RuleReference("factor", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element: Alternation(choices: [
                  RuleReference("STAR", isToken: true),
                  RuleReference("SLASH", isToken: true)
                ])),
                RuleReference("factor", isToken: false)
              ]))
            ]),
            lineNumber: 854),
        GrammarRule(
            name: "super_expr",
            body: Sequence(elements: [
              Literal("super"),
              Group(
                  element: Alternation(choices: [
                Literal(";"),
                Optional(element: RuleReference("super_args", isToken: false))
              ]))
            ]),
            lineNumber: 926),
        GrammarRule(
            name: "index_suffix",
            body: Sequence(elements: [
              NegativeLookahead(element: Literal("[ line start")),
              RuleReference("LBRACKET", isToken: true),
              RuleReference("expression", isToken: false),
              RuleReference("RBRACKET", isToken: true)
            ]),
            lineNumber: 954),
        GrammarRule(
            name: "factor",
            body: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("defined_expression", isToken: false),
                RuleReference("lambda_literal", isToken: false),
                RuleReference("super_expr", isToken: false),
                RuleReference("method_call", isToken: false),
                RuleReference("NUMBER", isToken: true),
                RuleReference("STRING", isToken: true),
                RuleReference("NAME", isToken: true),
                Group(
                    element: Sequence(elements: [
                  NegativeLookahead(element: Literal("end")),
                  NegativeLookahead(element: Literal("rescue")),
                  NegativeLookahead(element: Literal("ensure")),
                  NegativeLookahead(element: Literal("else")),
                  NegativeLookahead(element: Literal("elsif")),
                  NegativeLookahead(element: Literal("when")),
                  NegativeLookahead(element: Literal("then")),
                  NegativeLookahead(element: Literal("in")),
                  NegativeLookahead(element: Literal("do")),
                  NegativeLookahead(element: Literal("if_modifier")),
                  NegativeLookahead(element: Literal("unless_modifier")),
                  NegativeLookahead(element: Literal("while_modifier")),
                  NegativeLookahead(element: Literal("until_modifier")),
                  RuleReference("KEYWORD", isToken: true)
                ])),
                RuleReference("symbol_literal", isToken: false),
                RuleReference("array_literal", isToken: false),
                RuleReference("hash_literal", isToken: false),
                Sequence(elements: [
                  RuleReference("LPAREN", isToken: true),
                  RuleReference("expression", isToken: false),
                  RuleReference("RPAREN", isToken: true)
                ]),
                RuleReference("unary_minus", isToken: false),
                RuleReference("unary_plus", isToken: false)
              ])),
              Repetition(
                  element: Alternation(choices: [
                RuleReference("dot_call", isToken: false),
                RuleReference("scope_resolution", isToken: false),
                RuleReference("index_suffix", isToken: false)
              ]))
            ]),
            lineNumber: 958),
        GrammarRule(
            name: "lambda_literal",
            body: Sequence(elements: [
              Literal("->"),
              Optional(
                  element: Sequence(elements: [
                RuleReference("LPAREN", isToken: true),
                Optional(element: RuleReference("params", isToken: false)),
                RuleReference("RPAREN", isToken: true)
              ])),
              RuleReference("block", isToken: false)
            ]),
            lineNumber: 977),
        GrammarRule(
            name: "unary_minus",
            body: Sequence(elements: [
              RuleReference("MINUS", isToken: true),
              RuleReference("factor", isToken: false)
            ]),
            lineNumber: 978),
        GrammarRule(
            name: "unary_plus",
            body: Sequence(elements: [
              Literal("+ line start"),
              RuleReference("factor", isToken: false)
            ]),
            lineNumber: 985),
        GrammarRule(
            name: "defined_expression",
            body: Sequence(elements: [
              Literal("defined?"),
              RuleReference("factor", isToken: false)
            ]),
            lineNumber: 996),
        GrammarRule(
            name: "symbol_literal",
            body: Sequence(elements: [
              Literal(":"),
              Group(
                  element: Alternation(choices: [
                RuleReference("NAME", isToken: true),
                RuleReference("KEYWORD", isToken: true),
                RuleReference("STRING", isToken: true)
              ]))
            ]),
            lineNumber: 1003),
        GrammarRule(
            name: "array_literal",
            body: Sequence(elements: [
              RuleReference("LBRACKET", isToken: true),
              Optional(
                  element: Sequence(elements: [
                RuleReference("expression", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("expression", isToken: false)
                ]))
              ])),
              RuleReference("RBRACKET", isToken: true)
            ]),
            lineNumber: 1004),
        GrammarRule(
            name: "hash_literal",
            body: Sequence(elements: [
              RuleReference("LBRACE", isToken: true),
              Optional(
                  element: Sequence(elements: [
                RuleReference("hash_entry", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  RuleReference("hash_entry", isToken: false)
                ]))
              ])),
              RuleReference("RBRACE", isToken: true)
            ]),
            lineNumber: 1005),
        GrammarRule(
            name: "hash_entry",
            body: Alternation(choices: [
              Sequence(elements: [
                RuleReference("NAME", isToken: true),
                RuleReference("COLON", isToken: true),
                RuleReference("expression", isToken: false)
              ]),
              Sequence(elements: [
                RuleReference("NAME", isToken: true),
                RuleReference("COLON", isToken: true)
              ]),
              Sequence(elements: [
                RuleReference("expression", isToken: false),
                Literal("=>"),
                RuleReference("expression", isToken: false)
              ])
            ]),
            lineNumber: 1006),
      ],
    );

ParserGrammar _parserGrammarA553514a03dd() => ParserGrammar(
      version: 1,
      rules: [
        GrammarRule(
            name: "program",
            body: Sequence(elements: [
              Repetition(element: RuleReference("NEWLINE", isToken: true)),
              Optional(element: RuleReference("statement", isToken: false)),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("terms", isToken: false),
                RuleReference("statement", isToken: false)
              ])),
              Optional(element: RuleReference("terms", isToken: false))
            ]),
            lineNumber: 31),
        GrammarRule(
            name: "terms",
            body: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("SEMICOLON", isToken: true),
                RuleReference("NEWLINE", isToken: true)
              ])),
              Repetition(element: RuleReference("NEWLINE", isToken: true))
            ]),
            lineNumber: 32),
        GrammarRule(
            name: "statement",
            body: RuleReference("method_call", isToken: false),
            lineNumber: 33),
        GrammarRule(
            name: "method_call",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              RuleReference("LPAREN", isToken: true),
              Repetition(element: RuleReference("NEWLINE", isToken: true)),
              Optional(
                  element: Sequence(elements: [
                RuleReference("call_arg", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  Repetition(element: RuleReference("NEWLINE", isToken: true)),
                  RuleReference("call_arg", isToken: false)
                ]))
              ])),
              RuleReference("RPAREN", isToken: true)
            ]),
            lineNumber: 34),
        GrammarRule(
            name: "call_arg",
            body: RuleReference("expression", isToken: false),
            lineNumber: 35),
        GrammarRule(
            name: "expression",
            body: RuleReference("ternary", isToken: false),
            lineNumber: 37),
        GrammarRule(
            name: "ternary",
            body: RuleReference("range", isToken: false),
            lineNumber: 38),
        GrammarRule(
            name: "range",
            body: RuleReference("logical_or", isToken: false),
            lineNumber: 39),
        GrammarRule(
            name: "logical_or",
            body: RuleReference("logical_and", isToken: false),
            lineNumber: 40),
        GrammarRule(
            name: "logical_and",
            body: RuleReference("logical_not", isToken: false),
            lineNumber: 41),
        GrammarRule(
            name: "logical_not",
            body: RuleReference("comparison", isToken: false),
            lineNumber: 42),
        GrammarRule(
            name: "comparison",
            body: RuleReference("shift", isToken: false),
            lineNumber: 43),
        GrammarRule(
            name: "shift",
            body: RuleReference("sum", isToken: false),
            lineNumber: 44),
        GrammarRule(
            name: "sum",
            body: Sequence(elements: [
              RuleReference("term", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element: Alternation(choices: [
                  RuleReference("PLUS", isToken: true),
                  RuleReference("MINUS", isToken: true)
                ])),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("term", isToken: false)
              ]))
            ]),
            lineNumber: 45),
        GrammarRule(
            name: "term",
            body: Sequence(elements: [
              RuleReference("factor", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element: Alternation(choices: [
                  RuleReference("STAR", isToken: true),
                  RuleReference("SLASH", isToken: true),
                  RuleReference("PERCENT", isToken: true)
                ])),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("factor", isToken: false)
              ]))
            ]),
            lineNumber: 46),
        GrammarRule(
            name: "factor",
            body: Alternation(choices: [
              RuleReference("NUMBER", isToken: true),
              Sequence(elements: [
                RuleReference("LPAREN", isToken: true),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("expression", isToken: false),
                RuleReference("RPAREN", isToken: true)
              ]),
              RuleReference("unary_minus", isToken: false)
            ]),
            lineNumber: 47),
        GrammarRule(
            name: "unary_minus",
            body: Sequence(elements: [
              RuleReference("MINUS", isToken: true),
              Repetition(element: RuleReference("NEWLINE", isToken: true)),
              RuleReference("factor", isToken: false)
            ]),
            lineNumber: 48),
      ],
    );

ParserGrammar _parserGrammar61144adc1177() => ParserGrammar(
      version: 1,
      rules: [
        GrammarRule(
            name: "program",
            body: Sequence(elements: [
              Repetition(
                  element: Alternation(choices: [
                RuleReference("NEWLINE", isToken: true),
                RuleReference("SEMICOLON", isToken: true)
              ])),
              Optional(
                  element: Sequence(elements: [
                RuleReference("statement", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("terms", isToken: false),
                  RuleReference("statement", isToken: false)
                ])),
                Repetition(
                    element: Alternation(choices: [
                  RuleReference("NEWLINE", isToken: true),
                  RuleReference("SEMICOLON", isToken: true)
                ]))
              ]))
            ]),
            lineNumber: 39),
        GrammarRule(
            name: "terms",
            body: Sequence(elements: [
              Group(
                  element: Alternation(choices: [
                RuleReference("NEWLINE", isToken: true),
                RuleReference("SEMICOLON", isToken: true)
              ])),
              Repetition(
                  element: Alternation(choices: [
                RuleReference("NEWLINE", isToken: true),
                RuleReference("SEMICOLON", isToken: true)
              ]))
            ]),
            lineNumber: 40),
        GrammarRule(
            name: "statement",
            body: Alternation(choices: [
              RuleReference("method_call", isToken: false),
              RuleReference("method_call_no_paren", isToken: false)
            ]),
            lineNumber: 41),
        GrammarRule(
            name: "method_call",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              RuleReference("LPAREN", isToken: true),
              Repetition(element: RuleReference("NEWLINE", isToken: true)),
              Optional(
                  element: Sequence(elements: [
                RuleReference("call_arg", isToken: false),
                Repetition(
                    element: Sequence(elements: [
                  RuleReference("COMMA", isToken: true),
                  Repetition(element: RuleReference("NEWLINE", isToken: true)),
                  RuleReference("call_arg", isToken: false)
                ])),
                Repetition(element: RuleReference("NEWLINE", isToken: true))
              ])),
              RuleReference("RPAREN", isToken: true)
            ]),
            lineNumber: 42),
        GrammarRule(
            name: "method_call_no_paren",
            body: Sequence(elements: [
              RuleReference("NAME", isToken: true),
              NegativeLookahead(element: RuleReference("MINUS", isToken: true)),
              RuleReference("expression", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                RuleReference("COMMA", isToken: true),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("expression", isToken: false)
              ]))
            ]),
            lineNumber: 43),
        GrammarRule(
            name: "call_arg",
            body: RuleReference("expression", isToken: false),
            lineNumber: 44),
        GrammarRule(
            name: "expression",
            body: RuleReference("ternary", isToken: false),
            lineNumber: 46),
        GrammarRule(
            name: "ternary",
            body: RuleReference("range", isToken: false),
            lineNumber: 47),
        GrammarRule(
            name: "range",
            body: RuleReference("logical_or", isToken: false),
            lineNumber: 48),
        GrammarRule(
            name: "logical_or",
            body: RuleReference("logical_and", isToken: false),
            lineNumber: 49),
        GrammarRule(
            name: "logical_and",
            body: RuleReference("logical_not", isToken: false),
            lineNumber: 50),
        GrammarRule(
            name: "logical_not",
            body: RuleReference("comparison", isToken: false),
            lineNumber: 51),
        GrammarRule(
            name: "comparison",
            body: RuleReference("shift", isToken: false),
            lineNumber: 52),
        GrammarRule(
            name: "shift",
            body: RuleReference("sum", isToken: false),
            lineNumber: 53),
        GrammarRule(
            name: "sum",
            body: Sequence(elements: [
              RuleReference("term", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element: Alternation(choices: [
                  RuleReference("PLUS", isToken: true),
                  RuleReference("MINUS", isToken: true)
                ])),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("term", isToken: false)
              ]))
            ]),
            lineNumber: 54),
        GrammarRule(
            name: "term",
            body: Sequence(elements: [
              RuleReference("factor", isToken: false),
              Repetition(
                  element: Sequence(elements: [
                Group(
                    element: Alternation(choices: [
                  RuleReference("STAR", isToken: true),
                  RuleReference("SLASH", isToken: true),
                  RuleReference("PERCENT", isToken: true)
                ])),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("factor", isToken: false)
              ]))
            ]),
            lineNumber: 55),
        GrammarRule(
            name: "factor",
            body: Alternation(choices: [
              RuleReference("NUMBER", isToken: true),
              Sequence(elements: [
                RuleReference("LPAREN", isToken: true),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("expression", isToken: false),
                Repetition(element: RuleReference("NEWLINE", isToken: true)),
                RuleReference("RPAREN", isToken: true)
              ]),
              RuleReference("unary_minus", isToken: false)
            ]),
            lineNumber: 56),
        GrammarRule(
            name: "unary_minus",
            body: Sequence(elements: [
              RuleReference("MINUS", isToken: true),
              Repetition(element: RuleReference("NEWLINE", isToken: true)),
              RuleReference("factor", isToken: false)
            ]),
            lineNumber: 57),
      ],
    );
