// hnl-verilog 1
// source hnlf-sha256:4477791e8c53e85a1b1e532e74354a5bcd0a47e316a5709daec3966a0c6cc306
module \ingot4_top_w8 (
  input wire \clk ,
  input wire \rst ,
  input wire [7:0] \rom_data ,
  input wire \test ,
  output wire [7:0] \rom_addr ,
  output wire [3:0] \dbg ,
  output wire \cy ,
  output wire \halted ,
  output wire \phase
);
  // input bits
  wire \rom_data@0 ;
  wire \rom_data@1 ;
  wire \rom_data@2 ;
  wire \rom_data@3 ;
  wire \rom_data@4 ;
  wire \rom_data@5 ;
  wire \rom_data@6 ;
  wire \rom_data@7 ;
  assign {\rom_data@7 , \rom_data@6 , \rom_data@5 , \rom_data@4 , \rom_data@3 , \rom_data@2 , \rom_data@1 , \rom_data@0 } = \rom_data ;
  // flip-flop state
  reg \u_acc_acc_0#0 ;
  reg \u_acc_acc_0#1 ;
  reg \u_acc_acc_0#2 ;
  reg \u_acc_acc_0#3 ;
  reg \cy#0 ;
  reg \halted#0 ;
  reg \ir_q_0#0 ;
  reg \ir_q_1#0 ;
  reg \ir_q_2#0 ;
  reg \ir_q_3#0 ;
  reg \ir_q_4#0 ;
  reg \ir_q_5#0 ;
  reg \ir_q_6#0 ;
  reg \ir_q_7#0 ;
  reg \rom_addr#0 ;
  reg \rom_addr#1 ;
  reg \rom_addr#2 ;
  reg \rom_addr#3 ;
  reg \rom_addr#4 ;
  reg \rom_addr#5 ;
  reg \rom_addr#6 ;
  reg \rom_addr#7 ;
  reg \phase#0 ;
  reg \u_regs_r0_q_0#0 ;
  reg \u_regs_r0_q_1#0 ;
  reg \u_regs_r0_q_2#0 ;
  reg \u_regs_r0_q_3#0 ;
  reg \u_regs_r10_q_0#0 ;
  reg \u_regs_r10_q_1#0 ;
  reg \u_regs_r10_q_2#0 ;
  reg \u_regs_r10_q_3#0 ;
  reg \u_regs_r11_q_0#0 ;
  reg \u_regs_r11_q_1#0 ;
  reg \u_regs_r11_q_2#0 ;
  reg \u_regs_r11_q_3#0 ;
  reg \u_regs_r12_q_0#0 ;
  reg \u_regs_r12_q_1#0 ;
  reg \u_regs_r12_q_2#0 ;
  reg \u_regs_r12_q_3#0 ;
  reg \u_regs_r13_q_0#0 ;
  reg \u_regs_r13_q_1#0 ;
  reg \u_regs_r13_q_2#0 ;
  reg \u_regs_r13_q_3#0 ;
  reg \u_regs_r14_q_0#0 ;
  reg \u_regs_r14_q_1#0 ;
  reg \u_regs_r14_q_2#0 ;
  reg \u_regs_r14_q_3#0 ;
  reg \u_regs_r15_q_0#0 ;
  reg \u_regs_r15_q_1#0 ;
  reg \u_regs_r15_q_2#0 ;
  reg \u_regs_r15_q_3#0 ;
  reg \u_regs_r1_q_0#0 ;
  reg \u_regs_r1_q_1#0 ;
  reg \u_regs_r1_q_2#0 ;
  reg \u_regs_r1_q_3#0 ;
  reg \u_regs_r2_q_0#0 ;
  reg \u_regs_r2_q_1#0 ;
  reg \u_regs_r2_q_2#0 ;
  reg \u_regs_r2_q_3#0 ;
  reg \u_regs_r3_q_0#0 ;
  reg \u_regs_r3_q_1#0 ;
  reg \u_regs_r3_q_2#0 ;
  reg \u_regs_r3_q_3#0 ;
  reg \u_regs_r4_q_0#0 ;
  reg \u_regs_r4_q_1#0 ;
  reg \u_regs_r4_q_2#0 ;
  reg \u_regs_r4_q_3#0 ;
  reg \u_regs_r5_q_0#0 ;
  reg \u_regs_r5_q_1#0 ;
  reg \u_regs_r5_q_2#0 ;
  reg \u_regs_r5_q_3#0 ;
  reg \u_regs_r6_q_0#0 ;
  reg \u_regs_r6_q_1#0 ;
  reg \u_regs_r6_q_2#0 ;
  reg \u_regs_r6_q_3#0 ;
  reg \u_regs_r7_q_0#0 ;
  reg \u_regs_r7_q_1#0 ;
  reg \u_regs_r7_q_2#0 ;
  reg \u_regs_r7_q_3#0 ;
  reg \u_regs_r8_q_0#0 ;
  reg \u_regs_r8_q_1#0 ;
  reg \u_regs_r8_q_2#0 ;
  reg \u_regs_r8_q_3#0 ;
  reg \u_regs_r9_q_0#0 ;
  reg \u_regs_r9_q_1#0 ;
  reg \u_regs_r9_q_2#0 ;
  reg \u_regs_r9_q_3#0 ;
  reg \u_stack_e0_q_0#0 ;
  reg \u_stack_e0_q_1#0 ;
  reg \u_stack_e0_q_2#0 ;
  reg \u_stack_e0_q_3#0 ;
  reg \u_stack_e0_q_4#0 ;
  reg \u_stack_e0_q_5#0 ;
  reg \u_stack_e0_q_6#0 ;
  reg \u_stack_e0_q_7#0 ;
  reg \u_stack_e1_q_0#0 ;
  reg \u_stack_e1_q_1#0 ;
  reg \u_stack_e1_q_2#0 ;
  reg \u_stack_e1_q_3#0 ;
  reg \u_stack_e1_q_4#0 ;
  reg \u_stack_e1_q_5#0 ;
  reg \u_stack_e1_q_6#0 ;
  reg \u_stack_e1_q_7#0 ;
  reg \u_stack_e2_q_0#0 ;
  reg \u_stack_e2_q_1#0 ;
  reg \u_stack_e2_q_2#0 ;
  reg \u_stack_e2_q_3#0 ;
  reg \u_stack_e2_q_4#0 ;
  reg \u_stack_e2_q_5#0 ;
  reg \u_stack_e2_q_6#0 ;
  reg \u_stack_e2_q_7#0 ;
  reg \u_stack_ptr_0#0 ;
  reg \u_stack_ptr_0#1 ;
  // cell wires
  wire \#126 ;
  wire \#127 ;
  wire \#128 ;
  wire \#129 ;
  wire \#130 ;
  wire \#131 ;
  wire \#132 ;
  wire \#133 ;
  wire \#134 ;
  wire \#135 ;
  wire \#136 ;
  wire \#137 ;
  wire \#138 ;
  wire \#139 ;
  wire \#140 ;
  wire \#141 ;
  wire \#142 ;
  wire \#143 ;
  wire \#144 ;
  wire \#145 ;
  wire \#146 ;
  wire \#147 ;
  wire \#148 ;
  wire \#149 ;
  wire \#150 ;
  wire \#151 ;
  wire \#152 ;
  wire \#153 ;
  wire \#154 ;
  wire \#155 ;
  wire \#156 ;
  wire \#157 ;
  wire \#158 ;
  wire \#159 ;
  wire \#160 ;
  wire \#161 ;
  wire \#162 ;
  wire \#163 ;
  wire \#164 ;
  wire \#165 ;
  wire \#166 ;
  wire \#167 ;
  wire \#168 ;
  wire \#169 ;
  wire \#170 ;
  wire \#171 ;
  wire \#172 ;
  wire \#173 ;
  wire \#174 ;
  wire \#175 ;
  wire \#176 ;
  wire \#177 ;
  wire \#178 ;
  wire \#179 ;
  wire \#180 ;
  wire \#181 ;
  wire \#182 ;
  wire \#183 ;
  wire \#184 ;
  wire \#185 ;
  wire \#186 ;
  wire \#187 ;
  wire \#188 ;
  wire \#189 ;
  wire \#190 ;
  wire \#191 ;
  wire \#192 ;
  wire \#193 ;
  wire \#194 ;
  wire \#195 ;
  wire \#196 ;
  wire \#197 ;
  wire \#198 ;
  wire \#199 ;
  wire \#200 ;
  wire \#201 ;
  wire \#202 ;
  wire \#203 ;
  wire \#204 ;
  wire \#205 ;
  wire \#206 ;
  wire \#207 ;
  wire \#208 ;
  wire \#209 ;
  wire \#210 ;
  wire \#211 ;
  wire \#212 ;
  wire \#213 ;
  wire \#214 ;
  wire \#215 ;
  wire \#216 ;
  wire \#217 ;
  wire \#218 ;
  wire \#219 ;
  wire \#220 ;
  wire \#221 ;
  wire \#222 ;
  wire \#223 ;
  wire \#224 ;
  wire \#225 ;
  wire \#226 ;
  wire \#227 ;
  wire \#228 ;
  wire \#229 ;
  wire \#230 ;
  wire \#231 ;
  wire \#232 ;
  wire \#233 ;
  wire \#234 ;
  wire \#235 ;
  wire \#236 ;
  wire \#237 ;
  wire \#238 ;
  wire \#239 ;
  wire \#240 ;
  wire \#241 ;
  wire \#242 ;
  wire \#243 ;
  wire \#244 ;
  wire \#245 ;
  wire \#246 ;
  wire \#247 ;
  wire \#248 ;
  wire \#249 ;
  wire \#250 ;
  wire \#251 ;
  wire \#252 ;
  wire \#253 ;
  wire \#254 ;
  wire \#255 ;
  wire \#256 ;
  wire \#257 ;
  wire \#258 ;
  wire \#259 ;
  wire \#260 ;
  wire \#261 ;
  wire \#262 ;
  wire \#263 ;
  wire \#264 ;
  wire \#265 ;
  wire \#266 ;
  wire \#267 ;
  wire \#268 ;
  wire \#269 ;
  wire \#270 ;
  wire \#271 ;
  wire \#272 ;
  wire \#273 ;
  wire \#274 ;
  wire \#275 ;
  wire \#276 ;
  wire \#277 ;
  wire \#278 ;
  wire \#279 ;
  wire \#280 ;
  wire \#281 ;
  wire \#282 ;
  wire \#283 ;
  wire \#284 ;
  wire \#285 ;
  wire \#286 ;
  wire \#287 ;
  wire \#288 ;
  wire \#289 ;
  wire \#290 ;
  wire \#291 ;
  wire \#292 ;
  wire \#293 ;
  wire \#294 ;
  wire \#295 ;
  wire \#296 ;
  wire \#297 ;
  wire \#298 ;
  wire \#299 ;
  wire \#300 ;
  wire \#301 ;
  wire \#302 ;
  wire \#303 ;
  wire \#304 ;
  wire \#305 ;
  wire \#306 ;
  wire \#307 ;
  wire \#308 ;
  wire \#309 ;
  wire \#310 ;
  wire \#311 ;
  wire \#312 ;
  wire \#313 ;
  wire \#314 ;
  wire \#315 ;
  wire \#316 ;
  wire \#317 ;
  wire \#318 ;
  wire \#319 ;
  wire \#320 ;
  wire \#321 ;
  wire \#322 ;
  wire \#323 ;
  wire \#324 ;
  wire \#325 ;
  wire \#326 ;
  wire \#327 ;
  wire \#328 ;
  wire \#329 ;
  wire \#330 ;
  wire \#331 ;
  wire \#332 ;
  wire \#333 ;
  wire \#334 ;
  wire \#335 ;
  wire \#336 ;
  wire \#337 ;
  wire \#338 ;
  wire \#339 ;
  wire \#340 ;
  wire \#341 ;
  wire \#342 ;
  wire \#343 ;
  wire \#344 ;
  wire \#345 ;
  wire \#346 ;
  wire \#347 ;
  wire \#348 ;
  wire \#349 ;
  wire \#350 ;
  wire \#351 ;
  wire \#352 ;
  wire \#353 ;
  wire \#354 ;
  wire \#355 ;
  wire \#356 ;
  wire \#357 ;
  wire \#358 ;
  wire \#359 ;
  wire \#360 ;
  wire \#361 ;
  wire \#362 ;
  wire \#363 ;
  wire \#364 ;
  wire \#365 ;
  wire \#366 ;
  wire \#367 ;
  wire \#368 ;
  wire \#369 ;
  wire \#370 ;
  wire \#371 ;
  wire \#372 ;
  wire \#373 ;
  wire \#374 ;
  wire \#375 ;
  wire \#376 ;
  wire \#377 ;
  wire \#378 ;
  wire \#379 ;
  wire \#380 ;
  wire \#381 ;
  wire \#382 ;
  wire \#383 ;
  wire \#384 ;
  wire \#385 ;
  wire \#386 ;
  wire \#387 ;
  wire \#388 ;
  wire \#389 ;
  wire \#390 ;
  wire \#391 ;
  wire \#392 ;
  wire \#393 ;
  wire \#394 ;
  wire \#395 ;
  wire \#396 ;
  wire \#397 ;
  wire \#398 ;
  wire \#399 ;
  wire \#400 ;
  wire \#401 ;
  wire \#402 ;
  wire \#403 ;
  wire \#404 ;
  wire \#405 ;
  wire \#406 ;
  wire \#407 ;
  wire \#408 ;
  wire \#409 ;
  wire \#410 ;
  wire \#411 ;
  wire \#412 ;
  wire \#413 ;
  wire \#414 ;
  wire \#415 ;
  wire \#416 ;
  wire \#417 ;
  wire \#418 ;
  wire \#419 ;
  wire \#420 ;
  wire \#421 ;
  wire \#422 ;
  wire \#423 ;
  wire \#424 ;
  wire \#425 ;
  wire \#426 ;
  wire \#427 ;
  wire \#428 ;
  wire \#429 ;
  wire \#430 ;
  wire \#431 ;
  wire \#432 ;
  wire \#433 ;
  wire \#434 ;
  wire \#435 ;
  wire \#436 ;
  wire \#437 ;
  wire \#438 ;
  wire \#439 ;
  wire \#440 ;
  wire \#441 ;
  wire \#442 ;
  wire \#443 ;
  wire \#444 ;
  wire \#445 ;
  wire \#446 ;
  wire \#447 ;
  wire \#448 ;
  wire \#449 ;
  wire \#450 ;
  wire \#451 ;
  wire \#452 ;
  wire \#453 ;
  wire \#454 ;
  wire \#455 ;
  wire \#456 ;
  wire \#457 ;
  wire \#458 ;
  wire \#459 ;
  wire \#460 ;
  wire \#461 ;
  wire \#462 ;
  wire \#463 ;
  wire \#464 ;
  wire \#465 ;
  wire \#466 ;
  wire \#467 ;
  wire \#468 ;
  wire \#469 ;
  wire \#470 ;
  wire \#471 ;
  wire \#472 ;
  wire \#473 ;
  wire \#474 ;
  wire \#475 ;
  wire \#476 ;
  wire \#477 ;
  wire \#478 ;
  wire \#479 ;
  wire \#480 ;
  wire \#481 ;
  wire \#482 ;
  wire \#483 ;
  wire \#484 ;
  wire \#485 ;
  wire \#486 ;
  wire \#487 ;
  wire \#488 ;
  wire \#489 ;
  wire \#490 ;
  wire \#491 ;
  wire \#492 ;
  wire \#493 ;
  wire \#494 ;
  wire \#495 ;
  wire \#496 ;
  wire \#497 ;
  wire \#498 ;
  wire \#499 ;
  wire \#500 ;
  wire \#501 ;
  wire \#502 ;
  wire \#503 ;
  wire \#504 ;
  wire \#505 ;
  wire \#506 ;
  wire \#507 ;
  wire \#508 ;
  wire \#509 ;
  wire \#510 ;
  wire \#511 ;
  wire \#512 ;
  wire \#513 ;
  wire \#514 ;
  wire \#515 ;
  wire \#516 ;
  wire \#517 ;
  wire \#518 ;
  wire \#519 ;
  wire \#520 ;
  wire \#521 ;
  wire \#522 ;
  wire \#523 ;
  wire \#524 ;
  wire \#525 ;
  wire \#526 ;
  wire \#527 ;
  wire \#528 ;
  wire \#529 ;
  wire \#530 ;
  wire \#531 ;
  wire \#532 ;
  wire \#533 ;
  wire \#534 ;
  wire \#535 ;
  wire \#536 ;
  wire \#537 ;
  wire \#538 ;
  wire \#539 ;
  wire \#540 ;
  wire \#541 ;
  wire \#542 ;
  wire \#543 ;
  wire \#544 ;
  wire \#545 ;
  wire \#546 ;
  wire \#547 ;
  wire \#548 ;
  wire \#549 ;
  wire \#550 ;
  wire \#551 ;
  wire \#552 ;
  wire \#553 ;
  wire \#554 ;
  wire \#555 ;
  wire \#556 ;
  wire \#557 ;
  wire \#558 ;
  wire \#559 ;
  wire \#560 ;
  wire \#561 ;
  wire \#562 ;
  wire \#563 ;
  wire \#564 ;
  wire \#565 ;
  wire \#566 ;
  wire \#567 ;
  wire \#568 ;
  wire \#569 ;
  wire \#570 ;
  wire \#571 ;
  wire \#572 ;
  wire \#573 ;
  wire \#574 ;
  wire \#575 ;
  wire \#576 ;
  wire \#577 ;
  wire \#578 ;
  wire \#579 ;
  wire \#580 ;
  wire \#581 ;
  wire \#582 ;
  wire \#583 ;
  wire \#584 ;
  wire \#585 ;
  wire \#586 ;
  wire \#587 ;
  wire \#588 ;
  wire \#589 ;
  wire \#590 ;
  wire \#591 ;
  wire \#592 ;
  wire \#593 ;
  wire \#594 ;
  wire \#595 ;
  wire \#596 ;
  wire \#597 ;
  wire \#598 ;
  wire \#599 ;
  wire \#600 ;
  wire \#601 ;
  wire \#602 ;
  wire \#603 ;
  wire \#604 ;
  wire \#605 ;
  wire \#606 ;
  wire \#607 ;
  wire \#608 ;
  wire \#609 ;
  wire \#610 ;
  wire \#611 ;
  wire \#612 ;
  wire \#613 ;
  wire \#614 ;
  wire \#615 ;
  wire \#616 ;
  wire \#617 ;
  wire \#618 ;
  wire \#619 ;
  wire \#620 ;
  wire \#621 ;
  wire \#622 ;
  wire \#623 ;
  wire \#624 ;
  wire \#625 ;
  wire \#626 ;
  wire \#627 ;
  wire \#628 ;
  wire \#629 ;
  wire \#630 ;
  wire \#631 ;
  wire \#632 ;
  wire \#633 ;
  wire \#634 ;
  wire \#635 ;
  wire \#636 ;
  wire \#637 ;
  wire \#638 ;
  wire \#639 ;
  wire \#640 ;
  wire \#641 ;
  wire \#642 ;
  wire \#643 ;
  wire \#644 ;
  wire \#645 ;
  wire \#646 ;
  wire \#647 ;
  wire \#648 ;
  wire \#649 ;
  wire \#650 ;
  wire \#651 ;
  wire \#652 ;
  wire \#653 ;
  wire \#654 ;
  wire \#655 ;
  wire \#656 ;
  wire \#657 ;
  wire \#658 ;
  wire \#659 ;
  wire \#660 ;
  wire \#661 ;
  wire \#662 ;
  wire \#663 ;
  wire \#664 ;
  wire \#665 ;
  wire \#666 ;
  wire \#667 ;
  wire \#668 ;
  wire \#669 ;
  wire \#670 ;
  wire \#671 ;
  wire \#672 ;
  wire \#673 ;
  wire \#674 ;
  wire \#675 ;
  wire \#676 ;
  wire \#677 ;
  wire \#678 ;
  wire \#679 ;
  wire \#680 ;
  wire \#681 ;
  wire \#682 ;
  wire \#683 ;
  wire \#684 ;
  wire \#685 ;
  wire \#686 ;
  wire \#687 ;
  wire \#688 ;
  wire \#689 ;
  wire \#690 ;
  wire \#691 ;
  wire \#692 ;
  wire \#693 ;
  wire \#694 ;
  wire \#695 ;
  wire \#696 ;
  wire \#697 ;
  wire \#698 ;
  wire \#699 ;
  wire \#700 ;
  wire \#701 ;
  wire \#702 ;
  wire \#703 ;
  wire \#704 ;
  wire \#705 ;
  wire \#706 ;
  wire \#707 ;
  wire \#708 ;
  wire \#709 ;
  wire \#710 ;
  wire \#711 ;
  wire \#712 ;
  wire \#713 ;
  wire \#714 ;
  wire \#715 ;
  wire \#716 ;
  wire \#717 ;
  wire \#718 ;
  wire \#719 ;
  wire \#720 ;
  wire \#721 ;
  wire \#722 ;
  wire \#723 ;
  wire \#724 ;
  wire \#725 ;
  wire \#726 ;
  wire \#727 ;
  wire \#728 ;
  wire \#729 ;
  wire \#730 ;
  wire \#731 ;
  wire \#732 ;
  wire \#733 ;
  wire \#734 ;
  wire \#735 ;
  wire \#736 ;
  wire \#737 ;
  wire \#738 ;
  wire \#739 ;
  wire \#740 ;
  wire \#741 ;
  wire \#742 ;
  wire \#743 ;
  wire \#744 ;
  wire \#745 ;
  wire \#746 ;
  wire \#747 ;
  wire \#748 ;
  wire \#749 ;
  wire \#750 ;
  wire \#751 ;
  wire \#752 ;
  wire \#753 ;
  wire \#754 ;
  wire \#755 ;
  wire \#756 ;
  wire \#757 ;
  wire \#758 ;
  wire \#759 ;
  wire \#760 ;
  wire \#761 ;
  wire \#762 ;
  wire \#763 ;
  wire \#764 ;
  wire \#765 ;
  wire \#766 ;
  wire \#767 ;
  wire \#768 ;
  wire \#769 ;
  wire \#770 ;
  wire \#771 ;
  wire \#772 ;
  wire \#773 ;
  wire \#774 ;
  wire \#775 ;
  wire \#776 ;
  wire \#777 ;
  wire \#778 ;
  wire \#779 ;
  wire \#780 ;
  wire \#781 ;
  wire \#782 ;
  wire \#783 ;
  wire \#784 ;
  wire \#785 ;
  wire \#786 ;
  wire \#787 ;
  wire \#788 ;
  wire \#789 ;
  wire \#790 ;
  wire \#791 ;
  wire \#792 ;
  wire \#793 ;
  wire \#794 ;
  wire \#795 ;
  wire \#796 ;
  wire \#797 ;
  wire \#798 ;
  wire \#799 ;
  wire \#800 ;
  wire \#801 ;
  wire \#802 ;
  wire \#803 ;
  wire \#804 ;
  wire \#805 ;
  wire \#806 ;
  wire \#807 ;
  wire \#808 ;
  wire \#809 ;
  wire \#810 ;
  wire \#811 ;
  // cells
  assign \#126 = \u_acc_acc_0#0 ;
  assign \#127 = \u_acc_acc_0#1 ;
  assign \#128 = \u_acc_acc_0#2 ;
  assign \#129 = \u_acc_acc_0#3 ;
  assign \#130 = \cy#0 ;
  assign \#131 = ~\#130 ;
  assign \#132 = ~\phase#0 ;
  assign \#133 = 1'b1;
  assign \#134 = \#126 ;
  assign \#135 = ~\#134 ;
  assign \#136 = \#127 ;
  assign \#137 = ~\#136 ;
  assign \#138 = \#128 ;
  assign \#139 = ~\#138 ;
  assign \#140 = \#129 ;
  assign \#141 = ~\#140 ;
  assign \#142 = \phase#0 ? \ir_q_0#0 : \rom_data@0 ;
  assign \#143 = \#142 ;
  assign \#144 = ~\#143 ;
  assign \#145 = \#142 ;
  assign \#146 = \#142 ;
  assign \#147 = \#146 & \test ;
  assign \#148 = \phase#0 ? \ir_q_1#0 : \rom_data@1 ;
  assign \#149 = \#148 ;
  assign \#150 = ~\#149 ;
  assign \#151 = \#148 ;
  assign \#152 = \#148 ;
  assign \#153 = \#148 ;
  assign \#154 = \#153 & \cy#0 ;
  assign \#155 = \halted#0 ? \rom_data@0 : \#142 ;
  assign \#156 = \#155 ;
  assign \#157 = \halted#0 ? \rom_data@1 : \#148 ;
  assign \#158 = \#157 ;
  assign \#159 = \phase#0 ? \ir_q_2#0 : \rom_data@2 ;
  assign \#160 = \#159 ;
  assign \#161 = \#159 ;
  assign \#162 = ~\#161 ;
  assign \#163 = \#159 ;
  assign \#164 = \#159 ;
  assign \#165 = \halted#0 ? \rom_data@2 : \#159 ;
  assign \#166 = \#165 ;
  assign \#167 = \phase#0 ? \ir_q_3#0 : \rom_data@3 ;
  assign \#168 = \#167 ;
  assign \#169 = \#167 ;
  assign \#170 = \#167 ;
  assign \#171 = \#143 & \#150 & \#162 & \#170 ;
  assign \#172 = ~\#170 ;
  assign \#173 = \#143 & \#150 & \#162 & \#172 ;
  assign \#174 = \#144 & \#150 & \#162 & \#172 ;
  assign \#175 = \#143 & \#150 & \#162 & \#172 ;
  assign \#176 = \#144 & \#149 & \#162 & \#172 ;
  assign \#177 = \#143 & \#149 & \#162 & \#172 ;
  assign \#178 = \#144 & \#150 & \#161 & \#172 ;
  assign \#179 = \#143 & \#150 & \#161 & \#172 ;
  assign \#180 = \#144 & \#149 & \#161 & \#172 ;
  assign \#181 = \#143 & \#149 & \#161 & \#172 ;
  assign \#182 = \#167 ;
  assign \#183 = \halted#0 ? \rom_data@3 : \#167 ;
  assign \#184 = \#183 ;
  assign \#185 = \phase#0 ? \ir_q_4#0 : \rom_data@4 ;
  assign \#186 = \#185 ;
  assign \#187 = ~\#186 ;
  assign \#188 = \phase#0 ? \ir_q_5#0 : \rom_data@5 ;
  assign \#189 = \#188 ;
  assign \#190 = ~\#189 ;
  assign \#191 = \phase#0 ? \ir_q_6#0 : \rom_data@6 ;
  assign \#192 = \#191 ;
  assign \#193 = ~\#192 ;
  assign \#194 = \phase#0 ? \ir_q_7#0 : \rom_data@7 ;
  assign \#195 = \#194 ;
  assign \#196 = \#186 & \#190 & \#192 & \#195 ;
  assign \#197 = \#186 & \#189 & \#192 & \#195 ;
  assign \#198 = \#197 & \#171 ;
  assign \#199 = \#197 & \#174 ;
  assign \#200 = \#197 & \#175 ;
  assign \#201 = \#197 & \#176 ;
  assign \#202 = \#197 & \#177 ;
  assign \#203 = \#197 & \#178 ;
  assign \#204 = \#197 & \#179 ;
  assign \#205 = \#197 & \#180 ;
  assign \#206 = \#197 & \#181 ;
  assign \#207 = \#187 & \#190 & \#193 & \#195 ;
  assign \#208 = \#186 & \#190 & \#193 & \#195 ;
  assign \#209 = \#187 & \#189 & \#193 & \#195 ;
  assign \#210 = \#186 & \#189 & \#193 & \#195 ;
  assign \#211 = \#132 & \#210 ;
  assign \#212 = \#187 & \#190 & \#192 & \#195 ;
  assign \#213 = \#132 & \#212 ;
  assign \#214 = ~\#195 ;
  assign \#215 = \#187 & \#190 & \#193 & \#214 ;
  assign \#216 = \#215 & \#173 ;
  assign \#217 = \#132 & \#216 ;
  assign \#218 = \#186 & \#190 & \#193 & \#214 ;
  assign \#219 = \phase#0 & \#218 ;
  assign \#220 = \#187 & \#189 & \#193 & \#214 ;
  assign \#221 = \#220 & \#144 ;
  assign \#222 = \phase#0 & \#221 ;
  assign \#223 = \#187 & \#190 & \#192 & \#214 ;
  assign \#224 = \#186 & \#190 & \#192 & \#214 ;
  assign \#225 = \phase#0 & \#224 ;
  assign \#226 = \#206 | \#198 ;
  assign \#227 = \#196 | \#212 ;
  assign \#228 = \#132 & \#227 ;
  assign \#229 = \#204 | \#205 ;
  assign \#230 = \#223 | \#224 ;
  assign \#231 = \phase#0 & \#230 ;
  assign \#232 = \#196 | \#209 | \#210 | \#212 ;
  assign \#233 = \#207 | \#208 | \#199 | \#201 ;
  assign \#234 = \#206 | \#199 | \#204 | \#205 ;
  assign \#235 = \#234 | \#198 ;
  assign \#236 = \#132 & \#235 ;
  assign \#237 = ~\#236 ;
  assign \#238 = \#218 | \#223 | \#224 | \#221 ;
  assign \#239 = \#132 & \#238 ;
  assign \#240 = \#203 | \#204 | \#205 | \#206 ;
  assign \#241 = \#232 | \#233 | \#240 | \#198 ;
  assign \#242 = \#132 & \#241 ;
  assign \#243 = \#207 | \#208 | \#199 | \#200 ;
  assign \#244 = \#201 | \#202 | \#204 | \#205 ;
  assign \#245 = \#243 | \#244 | \#226 ;
  assign \#246 = \#132 & \#245 ;
  assign \#247 = \#196 | \#209 | \#210 | \#212 ;
  assign \#248 = \#208 | \#203 | \#202 | \#199 ;
  assign \#249 = \#247 | \#248 | \#205 ;
  assign \#250 = \#132 & \#249 ;
  assign \#251 = ~\#250 ;
  assign \#252 = \#207 | \#208 | \#200 | \#202 ;
  assign \#253 = \#252 | \#229 ;
  assign \#254 = \#132 & \#253 ;
  assign \#255 = ~\#254 ;
  assign \#256 = \#201 | \#203 | \#200 | \#202 ;
  assign \#257 = \#256 | \#198 ;
  assign \#258 = \#132 & \#257 ;
  assign \#259 = \#251 & \#255 & \#258 & \#236 ;
  assign \#260 = \#259 & \#131 ;
  assign \#261 = \#259 & \#130 ;
  assign \#262 = \#250 & \#255 & \#258 & \#236 ;
  assign \#263 = \#251 & \#254 & \#258 & \#236 ;
  assign \#264 = \#250 & \#254 & \#258 & \#236 ;
  assign \#265 = \#251 & \#255 & \#258 & \#237 ;
  assign \#266 = \#250 & \#255 & \#258 & \#237 ;
  assign \#267 = \#266 & \#135 ;
  assign \#268 = \#266 & \#137 ;
  assign \#269 = \#266 & \#139 ;
  assign \#270 = \#266 & \#141 ;
  assign \#271 = \#251 & \#254 & \#258 & \#237 ;
  assign \#272 = \#250 & \#254 & \#258 & \#237 ;
  assign \#273 = \#272 & \#131 ;
  assign \#274 = ~\#258 ;
  assign \#275 = \#251 & \#255 & \#274 & \#237 ;
  assign \#276 = \#250 & \#255 & \#274 & \#237 ;
  assign \#277 = \#250 & \#254 & \#274 & \#236 ;
  assign \#278 = \#277 & \#136 ;
  assign \#279 = \#277 & \#138 ;
  assign \#280 = \#277 & \#140 ;
  assign \#281 = \#277 & \#130 ;
  assign \#282 = \#277 & \#134 ;
  assign \#283 = \#251 & \#254 & \#274 & \#237 ;
  assign \#284 = \#250 & \#254 & \#274 & \#237 ;
  assign \#285 = \#251 & \#255 & \#274 & \#236 ;
  assign \#286 = \#251 & \#254 & \#274 & \#236 ;
  assign \#287 = \#286 & \#134 ;
  assign \#288 = \#286 & \#136 ;
  assign \#289 = \#286 & \#138 ;
  assign \#290 = \#286 & \#140 ;
  assign \#291 = \#263 | \#264 ;
  assign \#292 = \#288 | \#280 ;
  assign \#293 = \#263 | \#264 ;
  assign \#294 = \#283 | \#284 ;
  assign \#295 = \#285 | \#286 ;
  assign \#296 = \#295 & \#130 ;
  assign \#297 = \#283 | \#284 | \#265 ;
  assign \#298 = \#296 | \#278 | \#260 ;
  assign \#299 = \#287 | \#279 | \#261 ;
  assign \#300 = \#289 | \#281 | \#259 ;
  assign \#301 = \#275 | \#271 | \#272 | \#262 ;
  assign \#302 = \#301 | \#291 ;
  assign \#303 = \#302 & \#134 ;
  assign \#304 = \#302 & \#136 ;
  assign \#305 = \#302 & \#138 ;
  assign \#306 = \#302 & \#140 ;
  assign \#307 = \#275 | \#276 | \#266 | \#262 ;
  assign \#308 = \#307 | \#293 ;
  assign \#309 = \#308 & \#130 ;
  assign \#310 = \#130 ^ \#284 ;
  assign \#311 = \#310 & \#294 ;
  assign \#312 = \#311 | \#265 ;
  assign \#313 = \#231 ? \rom_data@0 : \rom_data@0 ;
  assign \#314 = \#231 ? \rom_data@1 : \rom_data@1 ;
  assign \#315 = \#231 ? \rom_data@2 : \rom_data@2 ;
  assign \#316 = \#231 ? \rom_data@3 : \rom_data@3 ;
  assign \#317 = \#231 ? \rom_data@4 : \rom_data@4 ;
  assign \#318 = \#231 ? \rom_data@5 : \rom_data@5 ;
  assign \#319 = \#231 ? \rom_data@6 : \rom_data@6 ;
  assign \#320 = \#231 ? \rom_data@7 : \rom_data@7 ;
  assign \#321 = ~(\u_acc_acc_0#0 | \u_acc_acc_0#1 | \u_acc_acc_0#2 | \u_acc_acc_0#3 );
  assign \#322 = \#164 & \#321 ;
  assign \#323 = \#322 | \#154 | \#147 ;
  assign \#324 = \#323 ^ \#182 ;
  assign \#325 = \#219 & \#324 ;
  assign \#326 = ~\halted#0 ;
  assign \#327 = \#242 & \#326 ;
  assign \#328 = \#246 & \#326 ;
  assign \#329 = \#211 & \#326 ;
  assign \#330 = \#222 & \#326 ;
  assign \#331 = \#225 & \#326 ;
  assign \#332 = \#213 & \#326 ;
  assign \#333 = \#239 & \#326 ;
  assign \#334 = \#217 & \#326 ;
  assign \#335 = \#330 ? \rom_data@6 : \#128 ;
  assign \#336 = \#335 ;
  assign \#337 = \#330 ? \rom_data@7 : \#129 ;
  assign \#338 = \#337 ;
  assign \#339 = \#333 ? \rom_data@0 : \ir_q_0#0 ;
  assign \#340 = \#333 ? \rom_data@1 : \ir_q_1#0 ;
  assign \#341 = \#333 ? \rom_data@2 : \ir_q_2#0 ;
  assign \#342 = \#333 ? \rom_data@3 : \ir_q_3#0 ;
  assign \#343 = \#333 ? \rom_data@4 : \ir_q_4#0 ;
  assign \#344 = \#333 ? \rom_data@5 : \ir_q_5#0 ;
  assign \#345 = \#333 ? \rom_data@6 : \ir_q_6#0 ;
  assign \#346 = \#333 ? \rom_data@7 : \ir_q_7#0 ;
  assign \#347 = \#330 ? \rom_data@4 : \#126 ;
  assign \#348 = \#347 ;
  assign \#349 = \#330 ? \rom_data@5 : \#127 ;
  assign \#350 = \#349 ;
  assign \#351 = \#329 | \#330 ;
  assign \#352 = \halted#0 | \#334 ;
  assign \#353 = \#213 | \#231 | \#325 ;
  assign \#354 = \#353 & \#326 ;
  assign \#355 = \#354 ;
  assign \#356 = \rom_addr#0 & \#326 ;
  assign \#357 = \rom_addr#1 & \#356 ;
  assign \#358 = \rom_addr#2 & \#357 ;
  assign \#359 = \rom_addr#3 & \#358 ;
  assign \#360 = \rom_addr#4 & \#359 ;
  assign \#361 = \rom_addr#5 & \#360 ;
  assign \#362 = \rom_addr#6 & \#361 ;
  assign \#363 = \rom_addr#0 ^ \#326 ;
  assign \#364 = \rom_addr#1 ^ \#356 ;
  assign \#365 = \rom_addr#2 ^ \#357 ;
  assign \#366 = \rom_addr#3 ^ \#358 ;
  assign \#367 = \rom_addr#4 ^ \#359 ;
  assign \#368 = \rom_addr#5 ^ \#360 ;
  assign \#369 = \rom_addr#6 ^ \#361 ;
  assign \#370 = \rom_addr#7 ^ \#362 ;
  assign \#371 = \#145 & \#151 & \#160 & \#168 ;
  assign \#372 = \#371 & \#351 ;
  assign \#373 = \#133 & \#152 & \#163 & \#169 ;
  assign \#374 = \#373 & \#330 ;
  assign \#375 = \#374 ? \rom_data@0 : \#348 ;
  assign \#376 = \#374 ? \rom_data@1 : \#350 ;
  assign \#377 = \#374 ? \rom_data@2 : \#336 ;
  assign \#378 = \#374 ? \rom_data@3 : \#338 ;
  assign \#379 = \#156 ? \u_regs_r1_q_0#0 : \u_regs_r0_q_0#0 ;
  assign \#380 = \#156 ? \u_regs_r1_q_1#0 : \u_regs_r0_q_1#0 ;
  assign \#381 = \#156 ? \u_regs_r1_q_2#0 : \u_regs_r0_q_2#0 ;
  assign \#382 = \#156 ? \u_regs_r1_q_3#0 : \u_regs_r0_q_3#0 ;
  assign \#383 = \#156 ? \u_regs_r3_q_0#0 : \u_regs_r2_q_0#0 ;
  assign \#384 = \#156 ? \u_regs_r3_q_1#0 : \u_regs_r2_q_1#0 ;
  assign \#385 = \#156 ? \u_regs_r3_q_2#0 : \u_regs_r2_q_2#0 ;
  assign \#386 = \#156 ? \u_regs_r3_q_3#0 : \u_regs_r2_q_3#0 ;
  assign \#387 = \#156 ? \u_regs_r5_q_0#0 : \u_regs_r4_q_0#0 ;
  assign \#388 = \#156 ? \u_regs_r5_q_1#0 : \u_regs_r4_q_1#0 ;
  assign \#389 = \#156 ? \u_regs_r5_q_2#0 : \u_regs_r4_q_2#0 ;
  assign \#390 = \#156 ? \u_regs_r5_q_3#0 : \u_regs_r4_q_3#0 ;
  assign \#391 = \#156 ? \u_regs_r7_q_0#0 : \u_regs_r6_q_0#0 ;
  assign \#392 = \#156 ? \u_regs_r7_q_1#0 : \u_regs_r6_q_1#0 ;
  assign \#393 = \#156 ? \u_regs_r7_q_2#0 : \u_regs_r6_q_2#0 ;
  assign \#394 = \#156 ? \u_regs_r7_q_3#0 : \u_regs_r6_q_3#0 ;
  assign \#395 = \#156 ? \u_regs_r9_q_0#0 : \u_regs_r8_q_0#0 ;
  assign \#396 = \#156 ? \u_regs_r9_q_1#0 : \u_regs_r8_q_1#0 ;
  assign \#397 = \#156 ? \u_regs_r9_q_2#0 : \u_regs_r8_q_2#0 ;
  assign \#398 = \#156 ? \u_regs_r9_q_3#0 : \u_regs_r8_q_3#0 ;
  assign \#399 = \#156 ? \u_regs_r11_q_0#0 : \u_regs_r10_q_0#0 ;
  assign \#400 = \#156 ? \u_regs_r11_q_1#0 : \u_regs_r10_q_1#0 ;
  assign \#401 = \#156 ? \u_regs_r11_q_2#0 : \u_regs_r10_q_2#0 ;
  assign \#402 = \#156 ? \u_regs_r11_q_3#0 : \u_regs_r10_q_3#0 ;
  assign \#403 = \#156 ? \u_regs_r13_q_0#0 : \u_regs_r12_q_0#0 ;
  assign \#404 = \#156 ? \u_regs_r13_q_1#0 : \u_regs_r12_q_1#0 ;
  assign \#405 = \#156 ? \u_regs_r13_q_2#0 : \u_regs_r12_q_2#0 ;
  assign \#406 = \#156 ? \u_regs_r13_q_3#0 : \u_regs_r12_q_3#0 ;
  assign \#407 = \#156 ? \u_regs_r15_q_0#0 : \u_regs_r14_q_0#0 ;
  assign \#408 = \#156 ? \u_regs_r15_q_1#0 : \u_regs_r14_q_1#0 ;
  assign \#409 = \#156 ? \u_regs_r15_q_2#0 : \u_regs_r14_q_2#0 ;
  assign \#410 = \#156 ? \u_regs_r15_q_3#0 : \u_regs_r14_q_3#0 ;
  assign \#411 = \#158 ? \#383 : \#379 ;
  assign \#412 = \#158 ? \#384 : \#380 ;
  assign \#413 = \#158 ? \#385 : \#381 ;
  assign \#414 = \#158 ? \#386 : \#382 ;
  assign \#415 = \#158 ? \#391 : \#387 ;
  assign \#416 = \#158 ? \#392 : \#388 ;
  assign \#417 = \#158 ? \#393 : \#389 ;
  assign \#418 = \#158 ? \#394 : \#390 ;
  assign \#419 = \#158 ? \#399 : \#395 ;
  assign \#420 = \#158 ? \#400 : \#396 ;
  assign \#421 = \#158 ? \#401 : \#397 ;
  assign \#422 = \#158 ? \#402 : \#398 ;
  assign \#423 = \#158 ? \#407 : \#403 ;
  assign \#424 = \#158 ? \#408 : \#404 ;
  assign \#425 = \#158 ? \#409 : \#405 ;
  assign \#426 = \#158 ? \#410 : \#406 ;
  assign \#427 = \#166 ? \#415 : \#411 ;
  assign \#428 = \#166 ? \#416 : \#412 ;
  assign \#429 = \#166 ? \#417 : \#413 ;
  assign \#430 = \#166 ? \#418 : \#414 ;
  assign \#431 = \#166 ? \#423 : \#419 ;
  assign \#432 = \#166 ? \#424 : \#420 ;
  assign \#433 = \#166 ? \#425 : \#421 ;
  assign \#434 = \#166 ? \#426 : \#422 ;
  assign \#435 = \#184 ? \#431 : \#427 ;
  assign \#436 = \#228 ? \#142 : \#435 ;
  assign \#437 = \#436 ;
  assign \#438 = \#276 & \#437 ;
  assign \#439 = \#437 ^ \#284 ;
  assign \#440 = \#439 & \#294 ;
  assign \#441 = \#134 & \#440 ;
  assign \#442 = \#134 ^ \#440 ;
  assign \#443 = \#442 & \#312 ;
  assign \#444 = \#441 | \#443 ;
  assign \#445 = \#442 ^ \#312 ;
  assign \#446 = \#297 & \#445 ;
  assign \#447 = \#446 | \#438 | \#303 | \#267 ;
  assign \#448 = \#447 | \#298 ;
  assign \#449 = \#327 ? \#448 : \u_acc_acc_0#0 ;
  assign \#450 = \halted#0 ? \#435 : \u_acc_acc_0#0 ;
  assign \#451 = \#184 ? \#432 : \#428 ;
  assign \#452 = \#228 ? \#148 : \#451 ;
  assign \#453 = \#452 ;
  assign \#454 = \#276 & \#453 ;
  assign \#455 = \#453 ^ \#284 ;
  assign \#456 = \#455 & \#294 ;
  assign \#457 = \#136 & \#456 ;
  assign \#458 = \#136 ^ \#456 ;
  assign \#459 = \#458 & \#444 ;
  assign \#460 = \#457 | \#459 ;
  assign \#461 = \#458 ^ \#444 ;
  assign \#462 = \#297 & \#461 ;
  assign \#463 = \#462 | \#454 | \#304 | \#268 ;
  assign \#464 = \#463 | \#299 ;
  assign \#465 = \#327 ? \#464 : \u_acc_acc_0#1 ;
  assign \#466 = \halted#0 ? \#451 : \u_acc_acc_0#1 ;
  assign \#467 = \#184 ? \#433 : \#429 ;
  assign \#468 = \#228 ? \#159 : \#467 ;
  assign \#469 = \#468 ;
  assign \#470 = \#276 & \#469 ;
  assign \#471 = \#469 ^ \#284 ;
  assign \#472 = \#471 & \#294 ;
  assign \#473 = \#138 & \#472 ;
  assign \#474 = \#138 ^ \#472 ;
  assign \#475 = \#474 & \#460 ;
  assign \#476 = \#473 | \#475 ;
  assign \#477 = \#474 ^ \#460 ;
  assign \#478 = \#297 & \#477 ;
  assign \#479 = \#478 | \#470 | \#305 | \#269 ;
  assign \#480 = \#479 | \#292 ;
  assign \#481 = \#327 ? \#480 : \u_acc_acc_0#2 ;
  assign \#482 = \halted#0 ? \#467 : \u_acc_acc_0#2 ;
  assign \#483 = \#184 ? \#434 : \#430 ;
  assign \#484 = \#228 ? \#167 : \#483 ;
  assign \#485 = \#484 ;
  assign \#486 = \#276 & \#485 ;
  assign \#487 = \#485 ^ \#284 ;
  assign \#488 = \#487 & \#294 ;
  assign \#489 = \#140 & \#488 ;
  assign \#490 = \#140 ^ \#488 ;
  assign \#491 = \#490 & \#476 ;
  assign \#492 = \#489 | \#491 ;
  assign \#493 = \#297 & \#492 ;
  assign \#494 = \#493 | \#309 | \#273 | \#290 ;
  assign \#495 = \#494 | \#282 ;
  assign \#496 = \#328 ? \#495 : \cy#0 ;
  assign \#497 = \#490 ^ \#476 ;
  assign \#498 = \#297 & \#497 ;
  assign \#499 = \#498 | \#486 | \#306 | \#270 ;
  assign \#500 = \#499 | \#300 ;
  assign \#501 = \#327 ? \#500 : \u_acc_acc_0#3 ;
  assign \#502 = \halted#0 ? \#483 : \u_acc_acc_0#3 ;
  assign \#503 = ~\#145 ;
  assign \#504 = \#503 & \#151 & \#160 & \#168 ;
  assign \#505 = \#504 & \#351 ;
  assign \#506 = ~\#151 ;
  assign \#507 = \#503 & \#506 & \#160 & \#168 ;
  assign \#508 = \#507 & \#351 ;
  assign \#509 = \#145 & \#506 & \#160 & \#168 ;
  assign \#510 = \#509 & \#351 ;
  assign \#511 = ~\#160 ;
  assign \#512 = \#503 & \#151 & \#511 & \#168 ;
  assign \#513 = \#512 & \#351 ;
  assign \#514 = \#145 & \#151 & \#511 & \#168 ;
  assign \#515 = \#514 & \#351 ;
  assign \#516 = \#503 & \#506 & \#511 & \#168 ;
  assign \#517 = \#516 & \#351 ;
  assign \#518 = \#145 & \#506 & \#511 & \#168 ;
  assign \#519 = \#518 & \#351 ;
  assign \#520 = ~\#168 ;
  assign \#521 = \#503 & \#506 & \#511 & \#520 ;
  assign \#522 = \#521 & \#351 ;
  assign \#523 = \#145 & \#506 & \#511 & \#520 ;
  assign \#524 = \#523 & \#351 ;
  assign \#525 = \#503 & \#151 & \#511 & \#520 ;
  assign \#526 = \#525 & \#351 ;
  assign \#527 = \#145 & \#151 & \#511 & \#520 ;
  assign \#528 = \#527 & \#351 ;
  assign \#529 = \#503 & \#506 & \#160 & \#520 ;
  assign \#530 = \#529 & \#351 ;
  assign \#531 = \#145 & \#506 & \#160 & \#520 ;
  assign \#532 = \#531 & \#351 ;
  assign \#533 = \#503 & \#151 & \#160 & \#520 ;
  assign \#534 = \#533 & \#351 ;
  assign \#535 = \#145 & \#151 & \#160 & \#520 ;
  assign \#536 = \#535 & \#351 ;
  assign \#537 = ~\#133 ;
  assign \#538 = \#537 & \#152 & \#163 & \#169 ;
  assign \#539 = \#538 & \#330 ;
  assign \#540 = \#539 ? \rom_data@0 : \#348 ;
  assign \#541 = \#539 ? \rom_data@1 : \#350 ;
  assign \#542 = \#539 ? \rom_data@2 : \#336 ;
  assign \#543 = \#539 ? \rom_data@3 : \#338 ;
  assign \#544 = ~\#152 ;
  assign \#545 = \#537 & \#544 & \#163 & \#169 ;
  assign \#546 = \#545 & \#330 ;
  assign \#547 = \#133 & \#544 & \#163 & \#169 ;
  assign \#548 = \#547 & \#330 ;
  assign \#549 = \#548 ? \rom_data@0 : \#348 ;
  assign \#550 = \#548 ? \rom_data@1 : \#350 ;
  assign \#551 = \#548 ? \rom_data@2 : \#336 ;
  assign \#552 = \#548 ? \rom_data@3 : \#338 ;
  assign \#553 = \#546 ? \rom_data@0 : \#348 ;
  assign \#554 = \#546 ? \rom_data@1 : \#350 ;
  assign \#555 = \#546 ? \rom_data@2 : \#336 ;
  assign \#556 = \#546 ? \rom_data@3 : \#338 ;
  assign \#557 = ~\#163 ;
  assign \#558 = \#537 & \#544 & \#557 & \#169 ;
  assign \#559 = \#558 & \#330 ;
  assign \#560 = \#133 & \#544 & \#557 & \#169 ;
  assign \#561 = \#560 & \#330 ;
  assign \#562 = \#537 & \#152 & \#557 & \#169 ;
  assign \#563 = \#562 & \#330 ;
  assign \#564 = \#133 & \#152 & \#557 & \#169 ;
  assign \#565 = \#564 & \#330 ;
  assign \#566 = \#559 ? \rom_data@0 : \#348 ;
  assign \#567 = \#559 ? \rom_data@1 : \#350 ;
  assign \#568 = \#559 ? \rom_data@2 : \#336 ;
  assign \#569 = \#559 ? \rom_data@3 : \#338 ;
  assign \#570 = \#561 ? \rom_data@0 : \#348 ;
  assign \#571 = \#561 ? \rom_data@1 : \#350 ;
  assign \#572 = \#561 ? \rom_data@2 : \#336 ;
  assign \#573 = \#561 ? \rom_data@3 : \#338 ;
  assign \#574 = \#563 ? \rom_data@0 : \#348 ;
  assign \#575 = \#563 ? \rom_data@1 : \#350 ;
  assign \#576 = \#563 ? \rom_data@2 : \#336 ;
  assign \#577 = \#563 ? \rom_data@3 : \#338 ;
  assign \#578 = \#565 ? \rom_data@0 : \#348 ;
  assign \#579 = \#565 ? \rom_data@1 : \#350 ;
  assign \#580 = \#565 ? \rom_data@2 : \#336 ;
  assign \#581 = \#565 ? \rom_data@3 : \#338 ;
  assign \#582 = ~\#169 ;
  assign \#583 = \#537 & \#544 & \#557 & \#582 ;
  assign \#584 = \#583 & \#330 ;
  assign \#585 = \#133 & \#544 & \#557 & \#582 ;
  assign \#586 = \#585 & \#330 ;
  assign \#587 = \#537 & \#152 & \#557 & \#582 ;
  assign \#588 = \#587 & \#330 ;
  assign \#589 = \#133 & \#152 & \#557 & \#582 ;
  assign \#590 = \#589 & \#330 ;
  assign \#591 = \#537 & \#544 & \#163 & \#582 ;
  assign \#592 = \#591 & \#330 ;
  assign \#593 = \#133 & \#544 & \#163 & \#582 ;
  assign \#594 = \#593 & \#330 ;
  assign \#595 = \#537 & \#152 & \#163 & \#582 ;
  assign \#596 = \#595 & \#330 ;
  assign \#597 = \#133 & \#152 & \#163 & \#582 ;
  assign \#598 = \#597 & \#330 ;
  assign \#599 = \#584 ? \rom_data@0 : \#348 ;
  assign \#600 = \#584 ? \rom_data@1 : \#350 ;
  assign \#601 = \#586 ? \rom_data@2 : \#336 ;
  assign \#602 = \#586 ? \rom_data@3 : \#338 ;
  assign \#603 = \#588 ? \rom_data@0 : \#348 ;
  assign \#604 = \#588 ? \rom_data@1 : \#350 ;
  assign \#605 = \#588 ? \rom_data@2 : \#336 ;
  assign \#606 = \#588 ? \rom_data@3 : \#338 ;
  assign \#607 = \#584 ? \rom_data@2 : \#336 ;
  assign \#608 = \#590 ? \rom_data@0 : \#348 ;
  assign \#609 = \#590 ? \rom_data@1 : \#350 ;
  assign \#610 = \#590 ? \rom_data@2 : \#336 ;
  assign \#611 = \#590 ? \rom_data@3 : \#338 ;
  assign \#612 = \#584 ? \rom_data@3 : \#338 ;
  assign \#613 = \#592 ? \rom_data@0 : \#348 ;
  assign \#614 = \#592 ? \rom_data@1 : \#350 ;
  assign \#615 = \#592 ? \rom_data@2 : \#336 ;
  assign \#616 = \#592 ? \rom_data@3 : \#338 ;
  assign \#617 = \#594 ? \rom_data@0 : \#348 ;
  assign \#618 = \#594 ? \rom_data@1 : \#350 ;
  assign \#619 = \#594 ? \rom_data@2 : \#336 ;
  assign \#620 = \#594 ? \rom_data@3 : \#338 ;
  assign \#621 = \#596 ? \rom_data@0 : \#348 ;
  assign \#622 = \#596 ? \rom_data@1 : \#350 ;
  assign \#623 = \#596 ? \rom_data@2 : \#336 ;
  assign \#624 = \#596 ? \rom_data@3 : \#338 ;
  assign \#625 = \#598 ? \rom_data@0 : \#348 ;
  assign \#626 = \#598 ? \rom_data@1 : \#350 ;
  assign \#627 = \#598 ? \rom_data@2 : \#336 ;
  assign \#628 = \#598 ? \rom_data@3 : \#338 ;
  assign \#629 = \#586 ? \rom_data@0 : \#348 ;
  assign \#630 = \#586 ? \rom_data@1 : \#350 ;
  assign \#631 = \#522 | \#584 ;
  assign \#632 = \#631 ? \#599 : \u_regs_r0_q_0#0 ;
  assign \#633 = \#631 ? \#600 : \u_regs_r0_q_1#0 ;
  assign \#634 = \#631 ? \#607 : \u_regs_r0_q_2#0 ;
  assign \#635 = \#631 ? \#612 : \u_regs_r0_q_3#0 ;
  assign \#636 = \#524 | \#586 ;
  assign \#637 = \#636 ? \#629 : \u_regs_r1_q_0#0 ;
  assign \#638 = \#636 ? \#630 : \u_regs_r1_q_1#0 ;
  assign \#639 = \#636 ? \#601 : \u_regs_r1_q_2#0 ;
  assign \#640 = \#636 ? \#602 : \u_regs_r1_q_3#0 ;
  assign \#641 = \#513 | \#563 ;
  assign \#642 = \#641 ? \#574 : \u_regs_r10_q_0#0 ;
  assign \#643 = \#641 ? \#575 : \u_regs_r10_q_1#0 ;
  assign \#644 = \#641 ? \#576 : \u_regs_r10_q_2#0 ;
  assign \#645 = \#641 ? \#577 : \u_regs_r10_q_3#0 ;
  assign \#646 = \#515 | \#565 ;
  assign \#647 = \#646 ? \#578 : \u_regs_r11_q_0#0 ;
  assign \#648 = \#646 ? \#579 : \u_regs_r11_q_1#0 ;
  assign \#649 = \#646 ? \#580 : \u_regs_r11_q_2#0 ;
  assign \#650 = \#646 ? \#581 : \u_regs_r11_q_3#0 ;
  assign \#651 = \#508 | \#546 ;
  assign \#652 = \#651 ? \#553 : \u_regs_r12_q_0#0 ;
  assign \#653 = \#651 ? \#554 : \u_regs_r12_q_1#0 ;
  assign \#654 = \#651 ? \#555 : \u_regs_r12_q_2#0 ;
  assign \#655 = \#651 ? \#556 : \u_regs_r12_q_3#0 ;
  assign \#656 = \#510 | \#548 ;
  assign \#657 = \#656 ? \#549 : \u_regs_r13_q_0#0 ;
  assign \#658 = \#656 ? \#550 : \u_regs_r13_q_1#0 ;
  assign \#659 = \#656 ? \#551 : \u_regs_r13_q_2#0 ;
  assign \#660 = \#656 ? \#552 : \u_regs_r13_q_3#0 ;
  assign \#661 = \#505 | \#539 ;
  assign \#662 = \#661 ? \#540 : \u_regs_r14_q_0#0 ;
  assign \#663 = \#661 ? \#541 : \u_regs_r14_q_1#0 ;
  assign \#664 = \#661 ? \#542 : \u_regs_r14_q_2#0 ;
  assign \#665 = \#661 ? \#543 : \u_regs_r14_q_3#0 ;
  assign \#666 = \#372 | \#374 ;
  assign \#667 = \#666 ? \#375 : \u_regs_r15_q_0#0 ;
  assign \#668 = \#666 ? \#376 : \u_regs_r15_q_1#0 ;
  assign \#669 = \#666 ? \#377 : \u_regs_r15_q_2#0 ;
  assign \#670 = \#666 ? \#378 : \u_regs_r15_q_3#0 ;
  assign \#671 = \#526 | \#588 ;
  assign \#672 = \#671 ? \#603 : \u_regs_r2_q_0#0 ;
  assign \#673 = \#671 ? \#604 : \u_regs_r2_q_1#0 ;
  assign \#674 = \#671 ? \#605 : \u_regs_r2_q_2#0 ;
  assign \#675 = \#671 ? \#606 : \u_regs_r2_q_3#0 ;
  assign \#676 = \#528 | \#590 ;
  assign \#677 = \#676 ? \#608 : \u_regs_r3_q_0#0 ;
  assign \#678 = \#676 ? \#609 : \u_regs_r3_q_1#0 ;
  assign \#679 = \#676 ? \#610 : \u_regs_r3_q_2#0 ;
  assign \#680 = \#676 ? \#611 : \u_regs_r3_q_3#0 ;
  assign \#681 = \#530 | \#592 ;
  assign \#682 = \#681 ? \#613 : \u_regs_r4_q_0#0 ;
  assign \#683 = \#681 ? \#614 : \u_regs_r4_q_1#0 ;
  assign \#684 = \#681 ? \#615 : \u_regs_r4_q_2#0 ;
  assign \#685 = \#681 ? \#616 : \u_regs_r4_q_3#0 ;
  assign \#686 = \#532 | \#594 ;
  assign \#687 = \#686 ? \#617 : \u_regs_r5_q_0#0 ;
  assign \#688 = \#686 ? \#618 : \u_regs_r5_q_1#0 ;
  assign \#689 = \#686 ? \#619 : \u_regs_r5_q_2#0 ;
  assign \#690 = \#686 ? \#620 : \u_regs_r5_q_3#0 ;
  assign \#691 = \#534 | \#596 ;
  assign \#692 = \#691 ? \#621 : \u_regs_r6_q_0#0 ;
  assign \#693 = \#691 ? \#622 : \u_regs_r6_q_1#0 ;
  assign \#694 = \#691 ? \#623 : \u_regs_r6_q_2#0 ;
  assign \#695 = \#691 ? \#624 : \u_regs_r6_q_3#0 ;
  assign \#696 = \#536 | \#598 ;
  assign \#697 = \#696 ? \#625 : \u_regs_r7_q_0#0 ;
  assign \#698 = \#696 ? \#626 : \u_regs_r7_q_1#0 ;
  assign \#699 = \#696 ? \#627 : \u_regs_r7_q_2#0 ;
  assign \#700 = \#696 ? \#628 : \u_regs_r7_q_3#0 ;
  assign \#701 = \#517 | \#559 ;
  assign \#702 = \#701 ? \#566 : \u_regs_r8_q_0#0 ;
  assign \#703 = \#701 ? \#567 : \u_regs_r8_q_1#0 ;
  assign \#704 = \#701 ? \#568 : \u_regs_r8_q_2#0 ;
  assign \#705 = \#701 ? \#569 : \u_regs_r8_q_3#0 ;
  assign \#706 = \#519 | \#561 ;
  assign \#707 = \#706 ? \#570 : \u_regs_r9_q_0#0 ;
  assign \#708 = \#706 ? \#571 : \u_regs_r9_q_1#0 ;
  assign \#709 = \#706 ? \#572 : \u_regs_r9_q_2#0 ;
  assign \#710 = \#706 ? \#573 : \u_regs_r9_q_3#0 ;
  assign \#711 = \u_stack_ptr_0#0 & 1'b1;
  assign \#712 = \u_stack_ptr_0#1 & \#711 ;
  assign \#713 = \u_stack_ptr_0#0 ? \u_stack_e1_q_0#0 : \u_stack_e0_q_0#0 ;
  assign \#714 = \u_stack_ptr_0#0 ? \u_stack_e1_q_1#0 : \u_stack_e0_q_1#0 ;
  assign \#715 = \u_stack_ptr_0#0 ? \u_stack_e1_q_2#0 : \u_stack_e0_q_2#0 ;
  assign \#716 = \u_stack_ptr_0#0 ? \u_stack_e1_q_3#0 : \u_stack_e0_q_3#0 ;
  assign \#717 = \u_stack_ptr_0#0 ? \u_stack_e1_q_4#0 : \u_stack_e0_q_4#0 ;
  assign \#718 = \u_stack_ptr_0#0 ? \u_stack_e1_q_5#0 : \u_stack_e0_q_5#0 ;
  assign \#719 = \u_stack_ptr_0#0 ? \u_stack_e1_q_6#0 : \u_stack_e0_q_6#0 ;
  assign \#720 = \u_stack_ptr_0#0 ? \u_stack_e1_q_7#0 : \u_stack_e0_q_7#0 ;
  assign \#721 = \u_stack_ptr_0#1 ? \u_stack_e2_q_0#0 : \#713 ;
  assign \#722 = \#213 ? \#721 : \#313 ;
  assign \#723 = \#722 ;
  assign \#724 = \#723 ;
  assign \#725 = \#355 ? \#724 : \#363 ;
  assign \#726 = \u_stack_ptr_0#1 ? \u_stack_e2_q_1#0 : \#714 ;
  assign \#727 = \#213 ? \#726 : \#314 ;
  assign \#728 = \#727 ;
  assign \#729 = \#728 ;
  assign \#730 = \#355 ? \#729 : \#364 ;
  assign \#731 = \u_stack_ptr_0#1 ? \u_stack_e2_q_2#0 : \#715 ;
  assign \#732 = \#213 ? \#731 : \#315 ;
  assign \#733 = \#732 ;
  assign \#734 = \#733 ;
  assign \#735 = \#355 ? \#734 : \#365 ;
  assign \#736 = \u_stack_ptr_0#1 ? \u_stack_e2_q_3#0 : \#716 ;
  assign \#737 = \#213 ? \#736 : \#316 ;
  assign \#738 = \#737 ;
  assign \#739 = \#738 ;
  assign \#740 = \#355 ? \#739 : \#366 ;
  assign \#741 = \u_stack_ptr_0#1 ? \u_stack_e2_q_4#0 : \#717 ;
  assign \#742 = \#213 ? \#741 : \#317 ;
  assign \#743 = \#742 ;
  assign \#744 = \#743 ;
  assign \#745 = \#355 ? \#744 : \#367 ;
  assign \#746 = \u_stack_ptr_0#1 ? \u_stack_e2_q_5#0 : \#718 ;
  assign \#747 = \#213 ? \#746 : \#318 ;
  assign \#748 = \#747 ;
  assign \#749 = \#748 ;
  assign \#750 = \#355 ? \#749 : \#368 ;
  assign \#751 = \u_stack_ptr_0#1 ? \u_stack_e2_q_6#0 : \#719 ;
  assign \#752 = \#213 ? \#751 : \#319 ;
  assign \#753 = \#752 ;
  assign \#754 = \#753 ;
  assign \#755 = \#355 ? \#754 : \#369 ;
  assign \#756 = \u_stack_ptr_0#1 ? \u_stack_e2_q_7#0 : \#720 ;
  assign \#757 = \#213 ? \#756 : \#320 ;
  assign \#758 = \#757 ;
  assign \#759 = \#758 ;
  assign \#760 = \#355 ? \#759 : \#370 ;
  assign \#761 = ~\u_stack_ptr_0#0 ;
  assign \#762 = \#761 & \u_stack_ptr_0#1 ;
  assign \#763 = ~\#762 ;
  assign \#764 = ~\u_stack_ptr_0#0 ;
  assign \#765 = \#764 & 1'b1;
  assign \#766 = ~\u_stack_ptr_0#1 ;
  assign \#767 = \#766 & \#765 ;
  assign \#768 = ~\u_stack_ptr_0#0 ;
  assign \#769 = ~\u_stack_ptr_0#1 ;
  assign \#770 = \#768 & \#769 ;
  assign \#771 = \u_stack_ptr_0#0 ^ 1'b1;
  assign \#772 = \#771 & \#763 ;
  assign \#773 = ~\#772 ;
  assign \#774 = \u_stack_ptr_0#1 ^ \#711 ;
  assign \#775 = \#774 & \#763 ;
  assign \#776 = \#773 & \#775 & \#331 ;
  assign \#777 = \#776 ? \#363 : \u_stack_e2_q_0#0 ;
  assign \#778 = \#776 ? \#364 : \u_stack_e2_q_1#0 ;
  assign \#779 = \#776 ? \#365 : \u_stack_e2_q_2#0 ;
  assign \#780 = \#776 ? \#366 : \u_stack_e2_q_3#0 ;
  assign \#781 = \#776 ? \#367 : \u_stack_e2_q_4#0 ;
  assign \#782 = \#776 ? \#368 : \u_stack_e2_q_5#0 ;
  assign \#783 = \#776 ? \#369 : \u_stack_e2_q_6#0 ;
  assign \#784 = \#776 ? \#370 : \u_stack_e2_q_7#0 ;
  assign \#785 = ~\#775 ;
  assign \#786 = \#773 & \#785 & \#331 ;
  assign \#787 = \#772 & \#785 & \#331 ;
  assign \#788 = \#786 ? \#367 : \u_stack_e0_q_4#0 ;
  assign \#789 = \#786 ? \#368 : \u_stack_e0_q_5#0 ;
  assign \#790 = \#786 ? \#369 : \u_stack_e0_q_6#0 ;
  assign \#791 = \#786 ? \#370 : \u_stack_e0_q_7#0 ;
  assign \#792 = \#787 ? \#363 : \u_stack_e1_q_0#0 ;
  assign \#793 = \#787 ? \#364 : \u_stack_e1_q_1#0 ;
  assign \#794 = \#787 ? \#365 : \u_stack_e1_q_2#0 ;
  assign \#795 = \#787 ? \#366 : \u_stack_e1_q_3#0 ;
  assign \#796 = \#787 ? \#367 : \u_stack_e1_q_4#0 ;
  assign \#797 = \#787 ? \#368 : \u_stack_e1_q_5#0 ;
  assign \#798 = \#787 ? \#369 : \u_stack_e1_q_6#0 ;
  assign \#799 = \#787 ? \#370 : \u_stack_e1_q_7#0 ;
  assign \#800 = \#786 ? \#363 : \u_stack_e0_q_0#0 ;
  assign \#801 = \#786 ? \#364 : \u_stack_e0_q_1#0 ;
  assign \#802 = \#786 ? \#365 : \u_stack_e0_q_2#0 ;
  assign \#803 = \#786 ? \#366 : \u_stack_e0_q_3#0 ;
  assign \#804 = \u_stack_ptr_0#0 ^ 1'b1;
  assign \#805 = \#770 ? 1'b0 : \#804 ;
  assign \#806 = \#332 ? \#805 : \u_stack_ptr_0#0 ;
  assign \#807 = \#331 ? \#772 : \#806 ;
  assign \#808 = \u_stack_ptr_0#1 ^ \#765 ;
  assign \#809 = \#770 ? 1'b1 : \#808 ;
  assign \#810 = \#332 ? \#809 : \u_stack_ptr_0#1 ;
  assign \#811 = \#331 ? \#775 : \#810 ;
  // flip-flops
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#0 <= 1'b0;
    else
      \u_acc_acc_0#0 <= \#449 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#1 <= 1'b0;
    else
      \u_acc_acc_0#1 <= \#465 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#2 <= 1'b0;
    else
      \u_acc_acc_0#2 <= \#481 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#3 <= 1'b0;
    else
      \u_acc_acc_0#3 <= \#501 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \cy#0 <= 1'b0;
    else
      \cy#0 <= \#496 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \halted#0 <= 1'b0;
    else
      \halted#0 <= \#352 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_0#0 <= 1'b0;
    else
      \ir_q_0#0 <= \#339 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_1#0 <= 1'b0;
    else
      \ir_q_1#0 <= \#340 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_2#0 <= 1'b0;
    else
      \ir_q_2#0 <= \#341 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_3#0 <= 1'b0;
    else
      \ir_q_3#0 <= \#342 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_4#0 <= 1'b0;
    else
      \ir_q_4#0 <= \#343 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_5#0 <= 1'b0;
    else
      \ir_q_5#0 <= \#344 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_6#0 <= 1'b0;
    else
      \ir_q_6#0 <= \#345 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_7#0 <= 1'b0;
    else
      \ir_q_7#0 <= \#346 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#0 <= 1'b0;
    else
      \rom_addr#0 <= \#725 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#1 <= 1'b0;
    else
      \rom_addr#1 <= \#730 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#2 <= 1'b0;
    else
      \rom_addr#2 <= \#735 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#3 <= 1'b0;
    else
      \rom_addr#3 <= \#740 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#4 <= 1'b0;
    else
      \rom_addr#4 <= \#745 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#5 <= 1'b0;
    else
      \rom_addr#5 <= \#750 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#6 <= 1'b0;
    else
      \rom_addr#6 <= \#755 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#7 <= 1'b0;
    else
      \rom_addr#7 <= \#760 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \phase#0 <= 1'b0;
    else
      \phase#0 <= \#333 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_0#0 <= 1'b0;
    else
      \u_regs_r0_q_0#0 <= \#632 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_1#0 <= 1'b0;
    else
      \u_regs_r0_q_1#0 <= \#633 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_2#0 <= 1'b0;
    else
      \u_regs_r0_q_2#0 <= \#634 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_3#0 <= 1'b0;
    else
      \u_regs_r0_q_3#0 <= \#635 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_0#0 <= 1'b0;
    else
      \u_regs_r10_q_0#0 <= \#642 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_1#0 <= 1'b0;
    else
      \u_regs_r10_q_1#0 <= \#643 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_2#0 <= 1'b0;
    else
      \u_regs_r10_q_2#0 <= \#644 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_3#0 <= 1'b0;
    else
      \u_regs_r10_q_3#0 <= \#645 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_0#0 <= 1'b0;
    else
      \u_regs_r11_q_0#0 <= \#647 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_1#0 <= 1'b0;
    else
      \u_regs_r11_q_1#0 <= \#648 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_2#0 <= 1'b0;
    else
      \u_regs_r11_q_2#0 <= \#649 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_3#0 <= 1'b0;
    else
      \u_regs_r11_q_3#0 <= \#650 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_0#0 <= 1'b0;
    else
      \u_regs_r12_q_0#0 <= \#652 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_1#0 <= 1'b0;
    else
      \u_regs_r12_q_1#0 <= \#653 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_2#0 <= 1'b0;
    else
      \u_regs_r12_q_2#0 <= \#654 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_3#0 <= 1'b0;
    else
      \u_regs_r12_q_3#0 <= \#655 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_0#0 <= 1'b0;
    else
      \u_regs_r13_q_0#0 <= \#657 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_1#0 <= 1'b0;
    else
      \u_regs_r13_q_1#0 <= \#658 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_2#0 <= 1'b0;
    else
      \u_regs_r13_q_2#0 <= \#659 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_3#0 <= 1'b0;
    else
      \u_regs_r13_q_3#0 <= \#660 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_0#0 <= 1'b0;
    else
      \u_regs_r14_q_0#0 <= \#662 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_1#0 <= 1'b0;
    else
      \u_regs_r14_q_1#0 <= \#663 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_2#0 <= 1'b0;
    else
      \u_regs_r14_q_2#0 <= \#664 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_3#0 <= 1'b0;
    else
      \u_regs_r14_q_3#0 <= \#665 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_0#0 <= 1'b0;
    else
      \u_regs_r15_q_0#0 <= \#667 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_1#0 <= 1'b0;
    else
      \u_regs_r15_q_1#0 <= \#668 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_2#0 <= 1'b0;
    else
      \u_regs_r15_q_2#0 <= \#669 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_3#0 <= 1'b0;
    else
      \u_regs_r15_q_3#0 <= \#670 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_0#0 <= 1'b0;
    else
      \u_regs_r1_q_0#0 <= \#637 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_1#0 <= 1'b0;
    else
      \u_regs_r1_q_1#0 <= \#638 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_2#0 <= 1'b0;
    else
      \u_regs_r1_q_2#0 <= \#639 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_3#0 <= 1'b0;
    else
      \u_regs_r1_q_3#0 <= \#640 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_0#0 <= 1'b0;
    else
      \u_regs_r2_q_0#0 <= \#672 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_1#0 <= 1'b0;
    else
      \u_regs_r2_q_1#0 <= \#673 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_2#0 <= 1'b0;
    else
      \u_regs_r2_q_2#0 <= \#674 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_3#0 <= 1'b0;
    else
      \u_regs_r2_q_3#0 <= \#675 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_0#0 <= 1'b0;
    else
      \u_regs_r3_q_0#0 <= \#677 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_1#0 <= 1'b0;
    else
      \u_regs_r3_q_1#0 <= \#678 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_2#0 <= 1'b0;
    else
      \u_regs_r3_q_2#0 <= \#679 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_3#0 <= 1'b0;
    else
      \u_regs_r3_q_3#0 <= \#680 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_0#0 <= 1'b0;
    else
      \u_regs_r4_q_0#0 <= \#682 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_1#0 <= 1'b0;
    else
      \u_regs_r4_q_1#0 <= \#683 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_2#0 <= 1'b0;
    else
      \u_regs_r4_q_2#0 <= \#684 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_3#0 <= 1'b0;
    else
      \u_regs_r4_q_3#0 <= \#685 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_0#0 <= 1'b0;
    else
      \u_regs_r5_q_0#0 <= \#687 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_1#0 <= 1'b0;
    else
      \u_regs_r5_q_1#0 <= \#688 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_2#0 <= 1'b0;
    else
      \u_regs_r5_q_2#0 <= \#689 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_3#0 <= 1'b0;
    else
      \u_regs_r5_q_3#0 <= \#690 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_0#0 <= 1'b0;
    else
      \u_regs_r6_q_0#0 <= \#692 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_1#0 <= 1'b0;
    else
      \u_regs_r6_q_1#0 <= \#693 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_2#0 <= 1'b0;
    else
      \u_regs_r6_q_2#0 <= \#694 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_3#0 <= 1'b0;
    else
      \u_regs_r6_q_3#0 <= \#695 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_0#0 <= 1'b0;
    else
      \u_regs_r7_q_0#0 <= \#697 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_1#0 <= 1'b0;
    else
      \u_regs_r7_q_1#0 <= \#698 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_2#0 <= 1'b0;
    else
      \u_regs_r7_q_2#0 <= \#699 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_3#0 <= 1'b0;
    else
      \u_regs_r7_q_3#0 <= \#700 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_0#0 <= 1'b0;
    else
      \u_regs_r8_q_0#0 <= \#702 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_1#0 <= 1'b0;
    else
      \u_regs_r8_q_1#0 <= \#703 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_2#0 <= 1'b0;
    else
      \u_regs_r8_q_2#0 <= \#704 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_3#0 <= 1'b0;
    else
      \u_regs_r8_q_3#0 <= \#705 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_0#0 <= 1'b0;
    else
      \u_regs_r9_q_0#0 <= \#707 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_1#0 <= 1'b0;
    else
      \u_regs_r9_q_1#0 <= \#708 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_2#0 <= 1'b0;
    else
      \u_regs_r9_q_2#0 <= \#709 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_3#0 <= 1'b0;
    else
      \u_regs_r9_q_3#0 <= \#710 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_0#0 <= 1'b0;
    else
      \u_stack_e0_q_0#0 <= \#800 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_1#0 <= 1'b0;
    else
      \u_stack_e0_q_1#0 <= \#801 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_2#0 <= 1'b0;
    else
      \u_stack_e0_q_2#0 <= \#802 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_3#0 <= 1'b0;
    else
      \u_stack_e0_q_3#0 <= \#803 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_4#0 <= 1'b0;
    else
      \u_stack_e0_q_4#0 <= \#788 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_5#0 <= 1'b0;
    else
      \u_stack_e0_q_5#0 <= \#789 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_6#0 <= 1'b0;
    else
      \u_stack_e0_q_6#0 <= \#790 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_7#0 <= 1'b0;
    else
      \u_stack_e0_q_7#0 <= \#791 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_0#0 <= 1'b0;
    else
      \u_stack_e1_q_0#0 <= \#792 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_1#0 <= 1'b0;
    else
      \u_stack_e1_q_1#0 <= \#793 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_2#0 <= 1'b0;
    else
      \u_stack_e1_q_2#0 <= \#794 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_3#0 <= 1'b0;
    else
      \u_stack_e1_q_3#0 <= \#795 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_4#0 <= 1'b0;
    else
      \u_stack_e1_q_4#0 <= \#796 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_5#0 <= 1'b0;
    else
      \u_stack_e1_q_5#0 <= \#797 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_6#0 <= 1'b0;
    else
      \u_stack_e1_q_6#0 <= \#798 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_7#0 <= 1'b0;
    else
      \u_stack_e1_q_7#0 <= \#799 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_0#0 <= 1'b0;
    else
      \u_stack_e2_q_0#0 <= \#777 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_1#0 <= 1'b0;
    else
      \u_stack_e2_q_1#0 <= \#778 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_2#0 <= 1'b0;
    else
      \u_stack_e2_q_2#0 <= \#779 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_3#0 <= 1'b0;
    else
      \u_stack_e2_q_3#0 <= \#780 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_4#0 <= 1'b0;
    else
      \u_stack_e2_q_4#0 <= \#781 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_5#0 <= 1'b0;
    else
      \u_stack_e2_q_5#0 <= \#782 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_6#0 <= 1'b0;
    else
      \u_stack_e2_q_6#0 <= \#783 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_7#0 <= 1'b0;
    else
      \u_stack_e2_q_7#0 <= \#784 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_ptr_0#0 <= 1'b0;
    else
      \u_stack_ptr_0#0 <= \#807 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_ptr_0#1 <= 1'b0;
    else
      \u_stack_ptr_0#1 <= \#811 ;
  // outputs
  assign \rom_addr = {\rom_addr#7 , \rom_addr#6 , \rom_addr#5 , \rom_addr#4 , \rom_addr#3 , \rom_addr#2 , \rom_addr#1 , \rom_addr#0 };
  assign \dbg = {\#502 , \#482 , \#466 , \#450 };
  assign \cy = \cy#0 ;
  assign \halted = \halted#0 ;
  assign \phase = \phase#0 ;
endmodule
