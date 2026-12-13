// hnl-verilog 1
// source hnlf-sha256:a6975a4a9a231802f934cb4da24ebfdec744e80eaa5be9a1baa25ad5606b9163
module \ingot4_top_w12 (
  input wire \clk ,
  input wire \rst ,
  input wire [7:0] \rom_data ,
  input wire \test ,
  output wire [11:0] \rom_addr ,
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
  reg \rom_addr#10 ;
  reg \rom_addr#11 ;
  reg \rom_addr#2 ;
  reg \rom_addr#3 ;
  reg \rom_addr#4 ;
  reg \rom_addr#5 ;
  reg \rom_addr#6 ;
  reg \rom_addr#7 ;
  reg \rom_addr#8 ;
  reg \rom_addr#9 ;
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
  reg \u_stack_e0_q_10#0 ;
  reg \u_stack_e0_q_11#0 ;
  reg \u_stack_e0_q_2#0 ;
  reg \u_stack_e0_q_3#0 ;
  reg \u_stack_e0_q_4#0 ;
  reg \u_stack_e0_q_5#0 ;
  reg \u_stack_e0_q_6#0 ;
  reg \u_stack_e0_q_7#0 ;
  reg \u_stack_e0_q_8#0 ;
  reg \u_stack_e0_q_9#0 ;
  reg \u_stack_e1_q_0#0 ;
  reg \u_stack_e1_q_1#0 ;
  reg \u_stack_e1_q_10#0 ;
  reg \u_stack_e1_q_11#0 ;
  reg \u_stack_e1_q_2#0 ;
  reg \u_stack_e1_q_3#0 ;
  reg \u_stack_e1_q_4#0 ;
  reg \u_stack_e1_q_5#0 ;
  reg \u_stack_e1_q_6#0 ;
  reg \u_stack_e1_q_7#0 ;
  reg \u_stack_e1_q_8#0 ;
  reg \u_stack_e1_q_9#0 ;
  reg \u_stack_e2_q_0#0 ;
  reg \u_stack_e2_q_1#0 ;
  reg \u_stack_e2_q_10#0 ;
  reg \u_stack_e2_q_11#0 ;
  reg \u_stack_e2_q_2#0 ;
  reg \u_stack_e2_q_3#0 ;
  reg \u_stack_e2_q_4#0 ;
  reg \u_stack_e2_q_5#0 ;
  reg \u_stack_e2_q_6#0 ;
  reg \u_stack_e2_q_7#0 ;
  reg \u_stack_e2_q_8#0 ;
  reg \u_stack_e2_q_9#0 ;
  reg \u_stack_ptr_0#0 ;
  reg \u_stack_ptr_0#1 ;
  // cell wires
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
  wire \#812 ;
  wire \#813 ;
  wire \#814 ;
  wire \#815 ;
  wire \#816 ;
  wire \#817 ;
  wire \#818 ;
  wire \#819 ;
  wire \#820 ;
  wire \#821 ;
  wire \#822 ;
  wire \#823 ;
  wire \#824 ;
  wire \#825 ;
  wire \#826 ;
  wire \#827 ;
  wire \#828 ;
  wire \#829 ;
  wire \#830 ;
  wire \#831 ;
  wire \#832 ;
  wire \#833 ;
  wire \#834 ;
  wire \#835 ;
  wire \#836 ;
  wire \#837 ;
  wire \#838 ;
  wire \#839 ;
  wire \#840 ;
  wire \#841 ;
  wire \#842 ;
  wire \#843 ;
  wire \#844 ;
  wire \#845 ;
  wire \#846 ;
  wire \#847 ;
  wire \#848 ;
  wire \#849 ;
  wire \#850 ;
  wire \#851 ;
  wire \#852 ;
  wire \#853 ;
  wire \#854 ;
  wire \#855 ;
  wire \#856 ;
  wire \#857 ;
  wire \#858 ;
  wire \#859 ;
  wire \#860 ;
  wire \#861 ;
  wire \#862 ;
  wire \#863 ;
  wire \#864 ;
  wire \#865 ;
  wire \#866 ;
  wire \#867 ;
  wire \#868 ;
  wire \#869 ;
  wire \#870 ;
  wire \#871 ;
  wire \#872 ;
  wire \#873 ;
  wire \#874 ;
  wire \#875 ;
  // cells
  assign \#142 = \u_acc_acc_0#0 ;
  assign \#143 = \u_acc_acc_0#1 ;
  assign \#144 = \u_acc_acc_0#2 ;
  assign \#145 = \u_acc_acc_0#3 ;
  assign \#146 = \cy#0 ;
  assign \#147 = ~\#146 ;
  assign \#148 = ~\phase#0 ;
  assign \#149 = 1'b1;
  assign \#150 = \#142 ;
  assign \#151 = ~\#150 ;
  assign \#152 = \#143 ;
  assign \#153 = ~\#152 ;
  assign \#154 = \#144 ;
  assign \#155 = ~\#154 ;
  assign \#156 = \#145 ;
  assign \#157 = ~\#156 ;
  assign \#158 = \phase#0 ? \ir_q_0#0 : \rom_data@0 ;
  assign \#159 = \#158 ;
  assign \#160 = ~\#159 ;
  assign \#161 = \#158 ;
  assign \#162 = \#158 ;
  assign \#163 = \#162 & \test ;
  assign \#164 = \phase#0 ? \ir_q_1#0 : \rom_data@1 ;
  assign \#165 = \#164 ;
  assign \#166 = ~\#165 ;
  assign \#167 = \#164 ;
  assign \#168 = \#164 ;
  assign \#169 = \#164 ;
  assign \#170 = \#169 & \cy#0 ;
  assign \#171 = \halted#0 ? \rom_data@0 : \#158 ;
  assign \#172 = \#171 ;
  assign \#173 = \halted#0 ? \rom_data@1 : \#164 ;
  assign \#174 = \#173 ;
  assign \#175 = \phase#0 ? \ir_q_2#0 : \rom_data@2 ;
  assign \#176 = \#175 ;
  assign \#177 = ~\#176 ;
  assign \#178 = \#175 ;
  assign \#179 = \#175 ;
  assign \#180 = \#175 ;
  assign \#181 = \halted#0 ? \rom_data@2 : \#175 ;
  assign \#182 = \#181 ;
  assign \#183 = \phase#0 ? \ir_q_3#0 : \rom_data@3 ;
  assign \#184 = \#183 ;
  assign \#185 = \#183 ;
  assign \#186 = \#159 & \#166 & \#177 & \#185 ;
  assign \#187 = ~\#185 ;
  assign \#188 = \#159 & \#166 & \#177 & \#187 ;
  assign \#189 = \#160 & \#166 & \#177 & \#187 ;
  assign \#190 = \#159 & \#166 & \#177 & \#187 ;
  assign \#191 = \#160 & \#165 & \#177 & \#187 ;
  assign \#192 = \#159 & \#165 & \#177 & \#187 ;
  assign \#193 = \#160 & \#166 & \#176 & \#187 ;
  assign \#194 = \#159 & \#166 & \#176 & \#187 ;
  assign \#195 = \#160 & \#165 & \#176 & \#187 ;
  assign \#196 = \#159 & \#165 & \#176 & \#187 ;
  assign \#197 = \#183 ;
  assign \#198 = \#183 ;
  assign \#199 = \halted#0 ? \rom_data@3 : \#183 ;
  assign \#200 = \#199 ;
  assign \#201 = \phase#0 ? \ir_q_4#0 : \rom_data@4 ;
  assign \#202 = \#201 ;
  assign \#203 = ~\#202 ;
  assign \#204 = \phase#0 ? \ir_q_5#0 : \rom_data@5 ;
  assign \#205 = \#204 ;
  assign \#206 = ~\#205 ;
  assign \#207 = \phase#0 ? \ir_q_6#0 : \rom_data@6 ;
  assign \#208 = \#207 ;
  assign \#209 = ~\#208 ;
  assign \#210 = \phase#0 ? \ir_q_7#0 : \rom_data@7 ;
  assign \#211 = \#210 ;
  assign \#212 = \#202 & \#206 & \#208 & \#211 ;
  assign \#213 = \#202 & \#205 & \#208 & \#211 ;
  assign \#214 = \#213 & \#186 ;
  assign \#215 = \#213 & \#189 ;
  assign \#216 = \#213 & \#190 ;
  assign \#217 = \#213 & \#191 ;
  assign \#218 = \#213 & \#192 ;
  assign \#219 = \#213 & \#193 ;
  assign \#220 = \#213 & \#194 ;
  assign \#221 = \#213 & \#195 ;
  assign \#222 = \#213 & \#196 ;
  assign \#223 = \#203 & \#206 & \#209 & \#211 ;
  assign \#224 = \#202 & \#206 & \#209 & \#211 ;
  assign \#225 = \#203 & \#205 & \#209 & \#211 ;
  assign \#226 = \#202 & \#205 & \#209 & \#211 ;
  assign \#227 = \#148 & \#226 ;
  assign \#228 = \#203 & \#206 & \#208 & \#211 ;
  assign \#229 = \#148 & \#228 ;
  assign \#230 = ~\#211 ;
  assign \#231 = \#203 & \#206 & \#209 & \#230 ;
  assign \#232 = \#231 & \#188 ;
  assign \#233 = \#148 & \#232 ;
  assign \#234 = \#202 & \#206 & \#209 & \#230 ;
  assign \#235 = \phase#0 & \#234 ;
  assign \#236 = \#203 & \#205 & \#209 & \#230 ;
  assign \#237 = \#236 & \#160 ;
  assign \#238 = \phase#0 & \#237 ;
  assign \#239 = \#203 & \#206 & \#208 & \#230 ;
  assign \#240 = \#202 & \#206 & \#208 & \#230 ;
  assign \#241 = \phase#0 & \#240 ;
  assign \#242 = \#222 | \#214 ;
  assign \#243 = \#212 | \#228 ;
  assign \#244 = \#148 & \#243 ;
  assign \#245 = \#220 | \#221 ;
  assign \#246 = \#239 | \#240 ;
  assign \#247 = \phase#0 & \#246 ;
  assign \#248 = \#212 | \#225 | \#226 | \#228 ;
  assign \#249 = \#223 | \#224 | \#215 | \#217 ;
  assign \#250 = \#222 | \#215 | \#220 | \#221 ;
  assign \#251 = \#250 | \#214 ;
  assign \#252 = \#148 & \#251 ;
  assign \#253 = ~\#252 ;
  assign \#254 = \#234 | \#239 | \#240 | \#237 ;
  assign \#255 = \#148 & \#254 ;
  assign \#256 = \#219 | \#220 | \#221 | \#222 ;
  assign \#257 = \#248 | \#249 | \#256 | \#214 ;
  assign \#258 = \#148 & \#257 ;
  assign \#259 = \#223 | \#224 | \#215 | \#216 ;
  assign \#260 = \#217 | \#218 | \#220 | \#221 ;
  assign \#261 = \#259 | \#260 | \#242 ;
  assign \#262 = \#148 & \#261 ;
  assign \#263 = \#212 | \#225 | \#226 | \#228 ;
  assign \#264 = \#224 | \#219 | \#218 | \#215 ;
  assign \#265 = \#263 | \#264 | \#221 ;
  assign \#266 = \#148 & \#265 ;
  assign \#267 = ~\#266 ;
  assign \#268 = \#223 | \#224 | \#216 | \#218 ;
  assign \#269 = \#268 | \#245 ;
  assign \#270 = \#148 & \#269 ;
  assign \#271 = ~\#270 ;
  assign \#272 = \#217 | \#219 | \#216 | \#218 ;
  assign \#273 = \#272 | \#214 ;
  assign \#274 = \#148 & \#273 ;
  assign \#275 = \#267 & \#271 & \#274 & \#252 ;
  assign \#276 = \#275 & \#147 ;
  assign \#277 = \#275 & \#146 ;
  assign \#278 = \#266 & \#271 & \#274 & \#252 ;
  assign \#279 = \#267 & \#270 & \#274 & \#252 ;
  assign \#280 = \#266 & \#270 & \#274 & \#252 ;
  assign \#281 = \#267 & \#271 & \#274 & \#253 ;
  assign \#282 = \#266 & \#271 & \#274 & \#253 ;
  assign \#283 = \#282 & \#151 ;
  assign \#284 = \#282 & \#153 ;
  assign \#285 = \#282 & \#155 ;
  assign \#286 = \#282 & \#157 ;
  assign \#287 = \#267 & \#270 & \#274 & \#253 ;
  assign \#288 = \#266 & \#270 & \#274 & \#253 ;
  assign \#289 = \#288 & \#147 ;
  assign \#290 = ~\#274 ;
  assign \#291 = \#267 & \#271 & \#290 & \#253 ;
  assign \#292 = \#266 & \#271 & \#290 & \#253 ;
  assign \#293 = \#266 & \#270 & \#290 & \#252 ;
  assign \#294 = \#293 & \#152 ;
  assign \#295 = \#293 & \#154 ;
  assign \#296 = \#293 & \#156 ;
  assign \#297 = \#293 & \#146 ;
  assign \#298 = \#293 & \#150 ;
  assign \#299 = \#267 & \#270 & \#290 & \#253 ;
  assign \#300 = \#266 & \#270 & \#290 & \#253 ;
  assign \#301 = \#267 & \#271 & \#290 & \#252 ;
  assign \#302 = \#267 & \#270 & \#290 & \#252 ;
  assign \#303 = \#302 & \#150 ;
  assign \#304 = \#302 & \#152 ;
  assign \#305 = \#302 & \#154 ;
  assign \#306 = \#302 & \#156 ;
  assign \#307 = \#279 | \#280 ;
  assign \#308 = \#304 | \#296 ;
  assign \#309 = \#279 | \#280 ;
  assign \#310 = \#299 | \#300 ;
  assign \#311 = \#301 | \#302 ;
  assign \#312 = \#311 & \#146 ;
  assign \#313 = \#299 | \#300 | \#281 ;
  assign \#314 = \#312 | \#294 | \#276 ;
  assign \#315 = \#303 | \#295 | \#277 ;
  assign \#316 = \#305 | \#297 | \#275 ;
  assign \#317 = \#291 | \#287 | \#288 | \#278 ;
  assign \#318 = \#317 | \#307 ;
  assign \#319 = \#318 & \#150 ;
  assign \#320 = \#318 & \#152 ;
  assign \#321 = \#318 & \#154 ;
  assign \#322 = \#318 & \#156 ;
  assign \#323 = \#291 | \#292 | \#282 | \#278 ;
  assign \#324 = \#323 | \#309 ;
  assign \#325 = \#324 & \#146 ;
  assign \#326 = \#146 ^ \#300 ;
  assign \#327 = \#326 & \#310 ;
  assign \#328 = \#327 | \#281 ;
  assign \#329 = \#247 ? \rom_data@0 : \rom_data@0 ;
  assign \#330 = \#247 ? \rom_data@1 : \rom_data@1 ;
  assign \#331 = \#247 ? \rom_data@2 : \rom_data@2 ;
  assign \#332 = \#247 ? \rom_data@3 : \rom_data@3 ;
  assign \#333 = \#247 ? \rom_data@4 : \rom_data@4 ;
  assign \#334 = \#247 ? \rom_data@5 : \rom_data@5 ;
  assign \#335 = \#247 ? \rom_data@6 : \rom_data@6 ;
  assign \#336 = \#247 ? \rom_data@7 : \rom_data@7 ;
  assign \#337 = ~(\u_acc_acc_0#0 | \u_acc_acc_0#1 | \u_acc_acc_0#2 | \u_acc_acc_0#3 );
  assign \#338 = \#180 & \#337 ;
  assign \#339 = \#338 | \#170 | \#163 ;
  assign \#340 = \#339 ^ \#198 ;
  assign \#341 = \#235 & \#340 ;
  assign \#342 = ~\halted#0 ;
  assign \#343 = \#258 & \#342 ;
  assign \#344 = \#262 & \#342 ;
  assign \#345 = \#227 & \#342 ;
  assign \#346 = \#238 & \#342 ;
  assign \#347 = \#241 & \#342 ;
  assign \#348 = \#229 & \#342 ;
  assign \#349 = \#255 & \#342 ;
  assign \#350 = \#233 & \#342 ;
  assign \#351 = \#346 ? \rom_data@6 : \#144 ;
  assign \#352 = \#351 ;
  assign \#353 = \#346 ? \rom_data@7 : \#145 ;
  assign \#354 = \#353 ;
  assign \#355 = \#349 ? \rom_data@0 : \ir_q_0#0 ;
  assign \#356 = \#349 ? \rom_data@1 : \ir_q_1#0 ;
  assign \#357 = \#349 ? \rom_data@2 : \ir_q_2#0 ;
  assign \#358 = \#349 ? \rom_data@3 : \ir_q_3#0 ;
  assign \#359 = \#349 ? \rom_data@4 : \ir_q_4#0 ;
  assign \#360 = \#349 ? \rom_data@5 : \ir_q_5#0 ;
  assign \#361 = \#349 ? \rom_data@6 : \ir_q_6#0 ;
  assign \#362 = \#349 ? \rom_data@7 : \ir_q_7#0 ;
  assign \#363 = \#346 ? \rom_data@4 : \#142 ;
  assign \#364 = \#363 ;
  assign \#365 = \#346 ? \rom_data@5 : \#143 ;
  assign \#366 = \#365 ;
  assign \#367 = \#345 | \#346 ;
  assign \#368 = \halted#0 | \#350 ;
  assign \#369 = \#229 | \#247 | \#341 ;
  assign \#370 = \#369 & \#342 ;
  assign \#371 = \#370 ;
  assign \#372 = \rom_addr#0 & \#342 ;
  assign \#373 = \rom_addr#1 & \#372 ;
  assign \#374 = \rom_addr#2 & \#373 ;
  assign \#375 = \rom_addr#3 & \#374 ;
  assign \#376 = \rom_addr#4 & \#375 ;
  assign \#377 = \rom_addr#5 & \#376 ;
  assign \#378 = \rom_addr#6 & \#377 ;
  assign \#379 = \rom_addr#7 & \#378 ;
  assign \#380 = \rom_addr#8 & \#379 ;
  assign \#381 = \rom_addr#9 & \#380 ;
  assign \#382 = \rom_addr#10 & \#381 ;
  assign \#383 = \rom_addr#0 ^ \#342 ;
  assign \#384 = \rom_addr#1 ^ \#372 ;
  assign \#385 = \rom_addr#10 ^ \#381 ;
  assign \#386 = \#247 ? \#175 : \#385 ;
  assign \#387 = \rom_addr#11 ^ \#382 ;
  assign \#388 = \#247 ? \#183 : \#387 ;
  assign \#389 = \rom_addr#2 ^ \#373 ;
  assign \#390 = \rom_addr#3 ^ \#374 ;
  assign \#391 = \rom_addr#4 ^ \#375 ;
  assign \#392 = \rom_addr#5 ^ \#376 ;
  assign \#393 = \rom_addr#6 ^ \#377 ;
  assign \#394 = \rom_addr#7 ^ \#378 ;
  assign \#395 = \rom_addr#8 ^ \#379 ;
  assign \#396 = \#247 ? \#158 : \#395 ;
  assign \#397 = \rom_addr#9 ^ \#380 ;
  assign \#398 = \#247 ? \#164 : \#397 ;
  assign \#399 = \#161 & \#167 & \#178 & \#184 ;
  assign \#400 = \#399 & \#367 ;
  assign \#401 = \#149 & \#168 & \#179 & \#197 ;
  assign \#402 = \#401 & \#346 ;
  assign \#403 = \#402 ? \rom_data@0 : \#364 ;
  assign \#404 = \#402 ? \rom_data@1 : \#366 ;
  assign \#405 = \#402 ? \rom_data@2 : \#352 ;
  assign \#406 = \#402 ? \rom_data@3 : \#354 ;
  assign \#407 = \#172 ? \u_regs_r1_q_0#0 : \u_regs_r0_q_0#0 ;
  assign \#408 = \#172 ? \u_regs_r1_q_1#0 : \u_regs_r0_q_1#0 ;
  assign \#409 = \#172 ? \u_regs_r1_q_2#0 : \u_regs_r0_q_2#0 ;
  assign \#410 = \#172 ? \u_regs_r1_q_3#0 : \u_regs_r0_q_3#0 ;
  assign \#411 = \#172 ? \u_regs_r3_q_0#0 : \u_regs_r2_q_0#0 ;
  assign \#412 = \#172 ? \u_regs_r3_q_1#0 : \u_regs_r2_q_1#0 ;
  assign \#413 = \#172 ? \u_regs_r3_q_2#0 : \u_regs_r2_q_2#0 ;
  assign \#414 = \#172 ? \u_regs_r3_q_3#0 : \u_regs_r2_q_3#0 ;
  assign \#415 = \#172 ? \u_regs_r5_q_0#0 : \u_regs_r4_q_0#0 ;
  assign \#416 = \#172 ? \u_regs_r5_q_1#0 : \u_regs_r4_q_1#0 ;
  assign \#417 = \#172 ? \u_regs_r5_q_2#0 : \u_regs_r4_q_2#0 ;
  assign \#418 = \#172 ? \u_regs_r5_q_3#0 : \u_regs_r4_q_3#0 ;
  assign \#419 = \#172 ? \u_regs_r7_q_0#0 : \u_regs_r6_q_0#0 ;
  assign \#420 = \#172 ? \u_regs_r7_q_1#0 : \u_regs_r6_q_1#0 ;
  assign \#421 = \#172 ? \u_regs_r7_q_2#0 : \u_regs_r6_q_2#0 ;
  assign \#422 = \#172 ? \u_regs_r7_q_3#0 : \u_regs_r6_q_3#0 ;
  assign \#423 = \#172 ? \u_regs_r9_q_0#0 : \u_regs_r8_q_0#0 ;
  assign \#424 = \#172 ? \u_regs_r9_q_1#0 : \u_regs_r8_q_1#0 ;
  assign \#425 = \#172 ? \u_regs_r9_q_2#0 : \u_regs_r8_q_2#0 ;
  assign \#426 = \#172 ? \u_regs_r9_q_3#0 : \u_regs_r8_q_3#0 ;
  assign \#427 = \#172 ? \u_regs_r11_q_0#0 : \u_regs_r10_q_0#0 ;
  assign \#428 = \#172 ? \u_regs_r11_q_1#0 : \u_regs_r10_q_1#0 ;
  assign \#429 = \#172 ? \u_regs_r11_q_2#0 : \u_regs_r10_q_2#0 ;
  assign \#430 = \#172 ? \u_regs_r11_q_3#0 : \u_regs_r10_q_3#0 ;
  assign \#431 = \#172 ? \u_regs_r13_q_0#0 : \u_regs_r12_q_0#0 ;
  assign \#432 = \#172 ? \u_regs_r13_q_1#0 : \u_regs_r12_q_1#0 ;
  assign \#433 = \#172 ? \u_regs_r13_q_2#0 : \u_regs_r12_q_2#0 ;
  assign \#434 = \#172 ? \u_regs_r13_q_3#0 : \u_regs_r12_q_3#0 ;
  assign \#435 = \#172 ? \u_regs_r15_q_0#0 : \u_regs_r14_q_0#0 ;
  assign \#436 = \#172 ? \u_regs_r15_q_1#0 : \u_regs_r14_q_1#0 ;
  assign \#437 = \#172 ? \u_regs_r15_q_2#0 : \u_regs_r14_q_2#0 ;
  assign \#438 = \#172 ? \u_regs_r15_q_3#0 : \u_regs_r14_q_3#0 ;
  assign \#439 = \#174 ? \#411 : \#407 ;
  assign \#440 = \#174 ? \#412 : \#408 ;
  assign \#441 = \#174 ? \#413 : \#409 ;
  assign \#442 = \#174 ? \#414 : \#410 ;
  assign \#443 = \#174 ? \#419 : \#415 ;
  assign \#444 = \#174 ? \#420 : \#416 ;
  assign \#445 = \#174 ? \#421 : \#417 ;
  assign \#446 = \#174 ? \#422 : \#418 ;
  assign \#447 = \#174 ? \#427 : \#423 ;
  assign \#448 = \#174 ? \#428 : \#424 ;
  assign \#449 = \#174 ? \#429 : \#425 ;
  assign \#450 = \#174 ? \#430 : \#426 ;
  assign \#451 = \#174 ? \#435 : \#431 ;
  assign \#452 = \#174 ? \#436 : \#432 ;
  assign \#453 = \#174 ? \#437 : \#433 ;
  assign \#454 = \#174 ? \#438 : \#434 ;
  assign \#455 = \#182 ? \#443 : \#439 ;
  assign \#456 = \#182 ? \#444 : \#440 ;
  assign \#457 = \#182 ? \#445 : \#441 ;
  assign \#458 = \#182 ? \#446 : \#442 ;
  assign \#459 = \#182 ? \#451 : \#447 ;
  assign \#460 = \#182 ? \#452 : \#448 ;
  assign \#461 = \#182 ? \#453 : \#449 ;
  assign \#462 = \#182 ? \#454 : \#450 ;
  assign \#463 = \#200 ? \#459 : \#455 ;
  assign \#464 = \#244 ? \#158 : \#463 ;
  assign \#465 = \#464 ;
  assign \#466 = \#292 & \#465 ;
  assign \#467 = \#465 ^ \#300 ;
  assign \#468 = \#467 & \#310 ;
  assign \#469 = \#150 & \#468 ;
  assign \#470 = \#150 ^ \#468 ;
  assign \#471 = \#470 & \#328 ;
  assign \#472 = \#469 | \#471 ;
  assign \#473 = \#470 ^ \#328 ;
  assign \#474 = \#313 & \#473 ;
  assign \#475 = \#474 | \#466 | \#319 | \#283 ;
  assign \#476 = \#475 | \#314 ;
  assign \#477 = \#343 ? \#476 : \u_acc_acc_0#0 ;
  assign \#478 = \halted#0 ? \#463 : \u_acc_acc_0#0 ;
  assign \#479 = \#200 ? \#460 : \#456 ;
  assign \#480 = \#244 ? \#164 : \#479 ;
  assign \#481 = \#480 ;
  assign \#482 = \#292 & \#481 ;
  assign \#483 = \#481 ^ \#300 ;
  assign \#484 = \#483 & \#310 ;
  assign \#485 = \#152 & \#484 ;
  assign \#486 = \#152 ^ \#484 ;
  assign \#487 = \#486 & \#472 ;
  assign \#488 = \#485 | \#487 ;
  assign \#489 = \#486 ^ \#472 ;
  assign \#490 = \#313 & \#489 ;
  assign \#491 = \#490 | \#482 | \#320 | \#284 ;
  assign \#492 = \#491 | \#315 ;
  assign \#493 = \#343 ? \#492 : \u_acc_acc_0#1 ;
  assign \#494 = \halted#0 ? \#479 : \u_acc_acc_0#1 ;
  assign \#495 = \#200 ? \#461 : \#457 ;
  assign \#496 = \#244 ? \#175 : \#495 ;
  assign \#497 = \#496 ;
  assign \#498 = \#292 & \#497 ;
  assign \#499 = \#497 ^ \#300 ;
  assign \#500 = \#499 & \#310 ;
  assign \#501 = \#154 & \#500 ;
  assign \#502 = \#154 ^ \#500 ;
  assign \#503 = \#502 & \#488 ;
  assign \#504 = \#501 | \#503 ;
  assign \#505 = \#502 ^ \#488 ;
  assign \#506 = \#313 & \#505 ;
  assign \#507 = \#506 | \#498 | \#321 | \#285 ;
  assign \#508 = \#507 | \#308 ;
  assign \#509 = \#343 ? \#508 : \u_acc_acc_0#2 ;
  assign \#510 = \halted#0 ? \#495 : \u_acc_acc_0#2 ;
  assign \#511 = \#200 ? \#462 : \#458 ;
  assign \#512 = \#244 ? \#183 : \#511 ;
  assign \#513 = \#512 ;
  assign \#514 = \#292 & \#513 ;
  assign \#515 = \#513 ^ \#300 ;
  assign \#516 = \#515 & \#310 ;
  assign \#517 = \#156 & \#516 ;
  assign \#518 = \#156 ^ \#516 ;
  assign \#519 = \#518 & \#504 ;
  assign \#520 = \#517 | \#519 ;
  assign \#521 = \#313 & \#520 ;
  assign \#522 = \#521 | \#325 | \#289 | \#306 ;
  assign \#523 = \#522 | \#298 ;
  assign \#524 = \#344 ? \#523 : \cy#0 ;
  assign \#525 = \#518 ^ \#504 ;
  assign \#526 = \#313 & \#525 ;
  assign \#527 = \#526 | \#514 | \#322 | \#286 ;
  assign \#528 = \#527 | \#316 ;
  assign \#529 = \#343 ? \#528 : \u_acc_acc_0#3 ;
  assign \#530 = \halted#0 ? \#511 : \u_acc_acc_0#3 ;
  assign \#531 = ~\#161 ;
  assign \#532 = \#531 & \#167 & \#178 & \#184 ;
  assign \#533 = \#532 & \#367 ;
  assign \#534 = ~\#167 ;
  assign \#535 = \#531 & \#534 & \#178 & \#184 ;
  assign \#536 = \#535 & \#367 ;
  assign \#537 = \#161 & \#534 & \#178 & \#184 ;
  assign \#538 = \#537 & \#367 ;
  assign \#539 = ~\#178 ;
  assign \#540 = \#531 & \#167 & \#539 & \#184 ;
  assign \#541 = \#540 & \#367 ;
  assign \#542 = \#161 & \#167 & \#539 & \#184 ;
  assign \#543 = \#542 & \#367 ;
  assign \#544 = \#531 & \#534 & \#539 & \#184 ;
  assign \#545 = \#544 & \#367 ;
  assign \#546 = \#161 & \#534 & \#539 & \#184 ;
  assign \#547 = \#546 & \#367 ;
  assign \#548 = ~\#184 ;
  assign \#549 = \#531 & \#534 & \#539 & \#548 ;
  assign \#550 = \#549 & \#367 ;
  assign \#551 = \#161 & \#534 & \#539 & \#548 ;
  assign \#552 = \#551 & \#367 ;
  assign \#553 = \#531 & \#167 & \#539 & \#548 ;
  assign \#554 = \#553 & \#367 ;
  assign \#555 = \#161 & \#167 & \#539 & \#548 ;
  assign \#556 = \#555 & \#367 ;
  assign \#557 = \#531 & \#534 & \#178 & \#548 ;
  assign \#558 = \#557 & \#367 ;
  assign \#559 = \#161 & \#534 & \#178 & \#548 ;
  assign \#560 = \#559 & \#367 ;
  assign \#561 = \#531 & \#167 & \#178 & \#548 ;
  assign \#562 = \#561 & \#367 ;
  assign \#563 = \#161 & \#167 & \#178 & \#548 ;
  assign \#564 = \#563 & \#367 ;
  assign \#565 = ~\#149 ;
  assign \#566 = \#565 & \#168 & \#179 & \#197 ;
  assign \#567 = \#566 & \#346 ;
  assign \#568 = \#567 ? \rom_data@0 : \#364 ;
  assign \#569 = \#567 ? \rom_data@1 : \#366 ;
  assign \#570 = \#567 ? \rom_data@2 : \#352 ;
  assign \#571 = \#567 ? \rom_data@3 : \#354 ;
  assign \#572 = ~\#168 ;
  assign \#573 = \#565 & \#572 & \#179 & \#197 ;
  assign \#574 = \#573 & \#346 ;
  assign \#575 = \#149 & \#572 & \#179 & \#197 ;
  assign \#576 = \#575 & \#346 ;
  assign \#577 = \#576 ? \rom_data@0 : \#364 ;
  assign \#578 = \#576 ? \rom_data@1 : \#366 ;
  assign \#579 = \#576 ? \rom_data@2 : \#352 ;
  assign \#580 = \#576 ? \rom_data@3 : \#354 ;
  assign \#581 = \#574 ? \rom_data@0 : \#364 ;
  assign \#582 = \#574 ? \rom_data@1 : \#366 ;
  assign \#583 = \#574 ? \rom_data@2 : \#352 ;
  assign \#584 = \#574 ? \rom_data@3 : \#354 ;
  assign \#585 = ~\#179 ;
  assign \#586 = \#565 & \#572 & \#585 & \#197 ;
  assign \#587 = \#586 & \#346 ;
  assign \#588 = \#149 & \#572 & \#585 & \#197 ;
  assign \#589 = \#588 & \#346 ;
  assign \#590 = \#565 & \#168 & \#585 & \#197 ;
  assign \#591 = \#590 & \#346 ;
  assign \#592 = \#149 & \#168 & \#585 & \#197 ;
  assign \#593 = \#592 & \#346 ;
  assign \#594 = \#587 ? \rom_data@0 : \#364 ;
  assign \#595 = \#587 ? \rom_data@1 : \#366 ;
  assign \#596 = \#587 ? \rom_data@2 : \#352 ;
  assign \#597 = \#587 ? \rom_data@3 : \#354 ;
  assign \#598 = \#589 ? \rom_data@0 : \#364 ;
  assign \#599 = \#589 ? \rom_data@1 : \#366 ;
  assign \#600 = \#589 ? \rom_data@2 : \#352 ;
  assign \#601 = \#589 ? \rom_data@3 : \#354 ;
  assign \#602 = \#591 ? \rom_data@0 : \#364 ;
  assign \#603 = \#591 ? \rom_data@1 : \#366 ;
  assign \#604 = \#591 ? \rom_data@2 : \#352 ;
  assign \#605 = \#591 ? \rom_data@3 : \#354 ;
  assign \#606 = \#593 ? \rom_data@0 : \#364 ;
  assign \#607 = \#593 ? \rom_data@1 : \#366 ;
  assign \#608 = \#593 ? \rom_data@2 : \#352 ;
  assign \#609 = \#593 ? \rom_data@3 : \#354 ;
  assign \#610 = ~\#197 ;
  assign \#611 = \#565 & \#572 & \#585 & \#610 ;
  assign \#612 = \#611 & \#346 ;
  assign \#613 = \#149 & \#572 & \#585 & \#610 ;
  assign \#614 = \#613 & \#346 ;
  assign \#615 = \#565 & \#168 & \#585 & \#610 ;
  assign \#616 = \#615 & \#346 ;
  assign \#617 = \#149 & \#168 & \#585 & \#610 ;
  assign \#618 = \#617 & \#346 ;
  assign \#619 = \#565 & \#572 & \#179 & \#610 ;
  assign \#620 = \#619 & \#346 ;
  assign \#621 = \#149 & \#572 & \#179 & \#610 ;
  assign \#622 = \#621 & \#346 ;
  assign \#623 = \#565 & \#168 & \#179 & \#610 ;
  assign \#624 = \#623 & \#346 ;
  assign \#625 = \#149 & \#168 & \#179 & \#610 ;
  assign \#626 = \#625 & \#346 ;
  assign \#627 = \#612 ? \rom_data@0 : \#364 ;
  assign \#628 = \#612 ? \rom_data@1 : \#366 ;
  assign \#629 = \#614 ? \rom_data@2 : \#352 ;
  assign \#630 = \#614 ? \rom_data@3 : \#354 ;
  assign \#631 = \#616 ? \rom_data@0 : \#364 ;
  assign \#632 = \#616 ? \rom_data@1 : \#366 ;
  assign \#633 = \#616 ? \rom_data@2 : \#352 ;
  assign \#634 = \#616 ? \rom_data@3 : \#354 ;
  assign \#635 = \#612 ? \rom_data@2 : \#352 ;
  assign \#636 = \#618 ? \rom_data@0 : \#364 ;
  assign \#637 = \#618 ? \rom_data@1 : \#366 ;
  assign \#638 = \#618 ? \rom_data@2 : \#352 ;
  assign \#639 = \#618 ? \rom_data@3 : \#354 ;
  assign \#640 = \#612 ? \rom_data@3 : \#354 ;
  assign \#641 = \#620 ? \rom_data@0 : \#364 ;
  assign \#642 = \#620 ? \rom_data@1 : \#366 ;
  assign \#643 = \#620 ? \rom_data@2 : \#352 ;
  assign \#644 = \#620 ? \rom_data@3 : \#354 ;
  assign \#645 = \#622 ? \rom_data@0 : \#364 ;
  assign \#646 = \#622 ? \rom_data@1 : \#366 ;
  assign \#647 = \#622 ? \rom_data@2 : \#352 ;
  assign \#648 = \#622 ? \rom_data@3 : \#354 ;
  assign \#649 = \#624 ? \rom_data@0 : \#364 ;
  assign \#650 = \#624 ? \rom_data@1 : \#366 ;
  assign \#651 = \#624 ? \rom_data@2 : \#352 ;
  assign \#652 = \#624 ? \rom_data@3 : \#354 ;
  assign \#653 = \#626 ? \rom_data@0 : \#364 ;
  assign \#654 = \#626 ? \rom_data@1 : \#366 ;
  assign \#655 = \#626 ? \rom_data@2 : \#352 ;
  assign \#656 = \#626 ? \rom_data@3 : \#354 ;
  assign \#657 = \#614 ? \rom_data@0 : \#364 ;
  assign \#658 = \#614 ? \rom_data@1 : \#366 ;
  assign \#659 = \#550 | \#612 ;
  assign \#660 = \#659 ? \#627 : \u_regs_r0_q_0#0 ;
  assign \#661 = \#659 ? \#628 : \u_regs_r0_q_1#0 ;
  assign \#662 = \#659 ? \#635 : \u_regs_r0_q_2#0 ;
  assign \#663 = \#659 ? \#640 : \u_regs_r0_q_3#0 ;
  assign \#664 = \#552 | \#614 ;
  assign \#665 = \#664 ? \#657 : \u_regs_r1_q_0#0 ;
  assign \#666 = \#664 ? \#658 : \u_regs_r1_q_1#0 ;
  assign \#667 = \#664 ? \#629 : \u_regs_r1_q_2#0 ;
  assign \#668 = \#664 ? \#630 : \u_regs_r1_q_3#0 ;
  assign \#669 = \#541 | \#591 ;
  assign \#670 = \#669 ? \#602 : \u_regs_r10_q_0#0 ;
  assign \#671 = \#669 ? \#603 : \u_regs_r10_q_1#0 ;
  assign \#672 = \#669 ? \#604 : \u_regs_r10_q_2#0 ;
  assign \#673 = \#669 ? \#605 : \u_regs_r10_q_3#0 ;
  assign \#674 = \#543 | \#593 ;
  assign \#675 = \#674 ? \#606 : \u_regs_r11_q_0#0 ;
  assign \#676 = \#674 ? \#607 : \u_regs_r11_q_1#0 ;
  assign \#677 = \#674 ? \#608 : \u_regs_r11_q_2#0 ;
  assign \#678 = \#674 ? \#609 : \u_regs_r11_q_3#0 ;
  assign \#679 = \#536 | \#574 ;
  assign \#680 = \#679 ? \#581 : \u_regs_r12_q_0#0 ;
  assign \#681 = \#679 ? \#582 : \u_regs_r12_q_1#0 ;
  assign \#682 = \#679 ? \#583 : \u_regs_r12_q_2#0 ;
  assign \#683 = \#679 ? \#584 : \u_regs_r12_q_3#0 ;
  assign \#684 = \#538 | \#576 ;
  assign \#685 = \#684 ? \#577 : \u_regs_r13_q_0#0 ;
  assign \#686 = \#684 ? \#578 : \u_regs_r13_q_1#0 ;
  assign \#687 = \#684 ? \#579 : \u_regs_r13_q_2#0 ;
  assign \#688 = \#684 ? \#580 : \u_regs_r13_q_3#0 ;
  assign \#689 = \#533 | \#567 ;
  assign \#690 = \#689 ? \#568 : \u_regs_r14_q_0#0 ;
  assign \#691 = \#689 ? \#569 : \u_regs_r14_q_1#0 ;
  assign \#692 = \#689 ? \#570 : \u_regs_r14_q_2#0 ;
  assign \#693 = \#689 ? \#571 : \u_regs_r14_q_3#0 ;
  assign \#694 = \#400 | \#402 ;
  assign \#695 = \#694 ? \#403 : \u_regs_r15_q_0#0 ;
  assign \#696 = \#694 ? \#404 : \u_regs_r15_q_1#0 ;
  assign \#697 = \#694 ? \#405 : \u_regs_r15_q_2#0 ;
  assign \#698 = \#694 ? \#406 : \u_regs_r15_q_3#0 ;
  assign \#699 = \#554 | \#616 ;
  assign \#700 = \#699 ? \#631 : \u_regs_r2_q_0#0 ;
  assign \#701 = \#699 ? \#632 : \u_regs_r2_q_1#0 ;
  assign \#702 = \#699 ? \#633 : \u_regs_r2_q_2#0 ;
  assign \#703 = \#699 ? \#634 : \u_regs_r2_q_3#0 ;
  assign \#704 = \#556 | \#618 ;
  assign \#705 = \#704 ? \#636 : \u_regs_r3_q_0#0 ;
  assign \#706 = \#704 ? \#637 : \u_regs_r3_q_1#0 ;
  assign \#707 = \#704 ? \#638 : \u_regs_r3_q_2#0 ;
  assign \#708 = \#704 ? \#639 : \u_regs_r3_q_3#0 ;
  assign \#709 = \#558 | \#620 ;
  assign \#710 = \#709 ? \#641 : \u_regs_r4_q_0#0 ;
  assign \#711 = \#709 ? \#642 : \u_regs_r4_q_1#0 ;
  assign \#712 = \#709 ? \#643 : \u_regs_r4_q_2#0 ;
  assign \#713 = \#709 ? \#644 : \u_regs_r4_q_3#0 ;
  assign \#714 = \#560 | \#622 ;
  assign \#715 = \#714 ? \#645 : \u_regs_r5_q_0#0 ;
  assign \#716 = \#714 ? \#646 : \u_regs_r5_q_1#0 ;
  assign \#717 = \#714 ? \#647 : \u_regs_r5_q_2#0 ;
  assign \#718 = \#714 ? \#648 : \u_regs_r5_q_3#0 ;
  assign \#719 = \#562 | \#624 ;
  assign \#720 = \#719 ? \#649 : \u_regs_r6_q_0#0 ;
  assign \#721 = \#719 ? \#650 : \u_regs_r6_q_1#0 ;
  assign \#722 = \#719 ? \#651 : \u_regs_r6_q_2#0 ;
  assign \#723 = \#719 ? \#652 : \u_regs_r6_q_3#0 ;
  assign \#724 = \#564 | \#626 ;
  assign \#725 = \#724 ? \#653 : \u_regs_r7_q_0#0 ;
  assign \#726 = \#724 ? \#654 : \u_regs_r7_q_1#0 ;
  assign \#727 = \#724 ? \#655 : \u_regs_r7_q_2#0 ;
  assign \#728 = \#724 ? \#656 : \u_regs_r7_q_3#0 ;
  assign \#729 = \#545 | \#587 ;
  assign \#730 = \#729 ? \#594 : \u_regs_r8_q_0#0 ;
  assign \#731 = \#729 ? \#595 : \u_regs_r8_q_1#0 ;
  assign \#732 = \#729 ? \#596 : \u_regs_r8_q_2#0 ;
  assign \#733 = \#729 ? \#597 : \u_regs_r8_q_3#0 ;
  assign \#734 = \#547 | \#589 ;
  assign \#735 = \#734 ? \#598 : \u_regs_r9_q_0#0 ;
  assign \#736 = \#734 ? \#599 : \u_regs_r9_q_1#0 ;
  assign \#737 = \#734 ? \#600 : \u_regs_r9_q_2#0 ;
  assign \#738 = \#734 ? \#601 : \u_regs_r9_q_3#0 ;
  assign \#739 = \u_stack_ptr_0#0 & 1'b1;
  assign \#740 = \u_stack_ptr_0#1 & \#739 ;
  assign \#741 = \u_stack_ptr_0#0 ? \u_stack_e1_q_0#0 : \u_stack_e0_q_0#0 ;
  assign \#742 = \u_stack_ptr_0#0 ? \u_stack_e1_q_1#0 : \u_stack_e0_q_1#0 ;
  assign \#743 = \u_stack_ptr_0#0 ? \u_stack_e1_q_2#0 : \u_stack_e0_q_2#0 ;
  assign \#744 = \u_stack_ptr_0#0 ? \u_stack_e1_q_3#0 : \u_stack_e0_q_3#0 ;
  assign \#745 = \u_stack_ptr_0#0 ? \u_stack_e1_q_4#0 : \u_stack_e0_q_4#0 ;
  assign \#746 = \u_stack_ptr_0#0 ? \u_stack_e1_q_5#0 : \u_stack_e0_q_5#0 ;
  assign \#747 = \u_stack_ptr_0#0 ? \u_stack_e1_q_6#0 : \u_stack_e0_q_6#0 ;
  assign \#748 = \u_stack_ptr_0#0 ? \u_stack_e1_q_7#0 : \u_stack_e0_q_7#0 ;
  assign \#749 = \u_stack_ptr_0#0 ? \u_stack_e1_q_8#0 : \u_stack_e0_q_8#0 ;
  assign \#750 = \u_stack_ptr_0#0 ? \u_stack_e1_q_9#0 : \u_stack_e0_q_9#0 ;
  assign \#751 = \u_stack_ptr_0#0 ? \u_stack_e1_q_10#0 : \u_stack_e0_q_10#0 ;
  assign \#752 = \u_stack_ptr_0#0 ? \u_stack_e1_q_11#0 : \u_stack_e0_q_11#0 ;
  assign \#753 = \u_stack_ptr_0#1 ? \u_stack_e2_q_0#0 : \#741 ;
  assign \#754 = \#229 ? \#753 : \#329 ;
  assign \#755 = \#754 ;
  assign \#756 = \#755 ;
  assign \#757 = \#371 ? \#756 : \#383 ;
  assign \#758 = \u_stack_ptr_0#1 ? \u_stack_e2_q_1#0 : \#742 ;
  assign \#759 = \#229 ? \#758 : \#330 ;
  assign \#760 = \#759 ;
  assign \#761 = \#760 ;
  assign \#762 = \#371 ? \#761 : \#384 ;
  assign \#763 = \u_stack_ptr_0#1 ? \u_stack_e2_q_2#0 : \#743 ;
  assign \#764 = \#229 ? \#763 : \#331 ;
  assign \#765 = \#764 ;
  assign \#766 = \#765 ;
  assign \#767 = \#371 ? \#766 : \#389 ;
  assign \#768 = \u_stack_ptr_0#1 ? \u_stack_e2_q_3#0 : \#744 ;
  assign \#769 = \#229 ? \#768 : \#332 ;
  assign \#770 = \#769 ;
  assign \#771 = \#770 ;
  assign \#772 = \#371 ? \#771 : \#390 ;
  assign \#773 = \u_stack_ptr_0#1 ? \u_stack_e2_q_4#0 : \#745 ;
  assign \#774 = \#229 ? \#773 : \#333 ;
  assign \#775 = \#774 ;
  assign \#776 = \#775 ;
  assign \#777 = \#371 ? \#776 : \#391 ;
  assign \#778 = \u_stack_ptr_0#1 ? \u_stack_e2_q_5#0 : \#746 ;
  assign \#779 = \#229 ? \#778 : \#334 ;
  assign \#780 = \#779 ;
  assign \#781 = \#780 ;
  assign \#782 = \#371 ? \#781 : \#392 ;
  assign \#783 = \u_stack_ptr_0#1 ? \u_stack_e2_q_6#0 : \#747 ;
  assign \#784 = \#229 ? \#783 : \#335 ;
  assign \#785 = \#784 ;
  assign \#786 = \#785 ;
  assign \#787 = \#371 ? \#786 : \#393 ;
  assign \#788 = \u_stack_ptr_0#1 ? \u_stack_e2_q_7#0 : \#748 ;
  assign \#789 = \#229 ? \#788 : \#336 ;
  assign \#790 = \#789 ;
  assign \#791 = \#790 ;
  assign \#792 = \#371 ? \#791 : \#394 ;
  assign \#793 = \u_stack_ptr_0#1 ? \u_stack_e2_q_8#0 : \#749 ;
  assign \#794 = \#229 ? \#793 : \#396 ;
  assign \#795 = \#794 ;
  assign \#796 = \#795 ;
  assign \#797 = \#371 ? \#796 : \#395 ;
  assign \#798 = \u_stack_ptr_0#1 ? \u_stack_e2_q_9#0 : \#750 ;
  assign \#799 = \#229 ? \#798 : \#398 ;
  assign \#800 = \#799 ;
  assign \#801 = \#800 ;
  assign \#802 = \#371 ? \#801 : \#397 ;
  assign \#803 = \u_stack_ptr_0#1 ? \u_stack_e2_q_10#0 : \#751 ;
  assign \#804 = \#229 ? \#803 : \#386 ;
  assign \#805 = \#804 ;
  assign \#806 = \#805 ;
  assign \#807 = \#371 ? \#806 : \#385 ;
  assign \#808 = \u_stack_ptr_0#1 ? \u_stack_e2_q_11#0 : \#752 ;
  assign \#809 = \#229 ? \#808 : \#388 ;
  assign \#810 = \#809 ;
  assign \#811 = \#810 ;
  assign \#812 = \#371 ? \#811 : \#387 ;
  assign \#813 = ~\u_stack_ptr_0#0 ;
  assign \#814 = \#813 & \u_stack_ptr_0#1 ;
  assign \#815 = ~\#814 ;
  assign \#816 = ~\u_stack_ptr_0#0 ;
  assign \#817 = \#816 & 1'b1;
  assign \#818 = ~\u_stack_ptr_0#1 ;
  assign \#819 = \#818 & \#817 ;
  assign \#820 = ~\u_stack_ptr_0#0 ;
  assign \#821 = ~\u_stack_ptr_0#1 ;
  assign \#822 = \#820 & \#821 ;
  assign \#823 = \u_stack_ptr_0#0 ^ 1'b1;
  assign \#824 = \#823 & \#815 ;
  assign \#825 = ~\#824 ;
  assign \#826 = \u_stack_ptr_0#1 ^ \#739 ;
  assign \#827 = \#826 & \#815 ;
  assign \#828 = \#825 & \#827 & \#347 ;
  assign \#829 = \#828 ? \#383 : \u_stack_e2_q_0#0 ;
  assign \#830 = \#828 ? \#384 : \u_stack_e2_q_1#0 ;
  assign \#831 = \#828 ? \#389 : \u_stack_e2_q_2#0 ;
  assign \#832 = \#828 ? \#390 : \u_stack_e2_q_3#0 ;
  assign \#833 = \#828 ? \#391 : \u_stack_e2_q_4#0 ;
  assign \#834 = \#828 ? \#392 : \u_stack_e2_q_5#0 ;
  assign \#835 = \#828 ? \#393 : \u_stack_e2_q_6#0 ;
  assign \#836 = \#828 ? \#394 : \u_stack_e2_q_7#0 ;
  assign \#837 = \#828 ? \#395 : \u_stack_e2_q_8#0 ;
  assign \#838 = \#828 ? \#397 : \u_stack_e2_q_9#0 ;
  assign \#839 = \#828 ? \#385 : \u_stack_e2_q_10#0 ;
  assign \#840 = \#828 ? \#387 : \u_stack_e2_q_11#0 ;
  assign \#841 = ~\#827 ;
  assign \#842 = \#825 & \#841 & \#347 ;
  assign \#843 = \#824 & \#841 & \#347 ;
  assign \#844 = \#842 ? \#391 : \u_stack_e0_q_4#0 ;
  assign \#845 = \#842 ? \#392 : \u_stack_e0_q_5#0 ;
  assign \#846 = \#842 ? \#393 : \u_stack_e0_q_6#0 ;
  assign \#847 = \#842 ? \#394 : \u_stack_e0_q_7#0 ;
  assign \#848 = \#842 ? \#395 : \u_stack_e0_q_8#0 ;
  assign \#849 = \#842 ? \#397 : \u_stack_e0_q_9#0 ;
  assign \#850 = \#842 ? \#385 : \u_stack_e0_q_10#0 ;
  assign \#851 = \#842 ? \#387 : \u_stack_e0_q_11#0 ;
  assign \#852 = \#843 ? \#383 : \u_stack_e1_q_0#0 ;
  assign \#853 = \#843 ? \#384 : \u_stack_e1_q_1#0 ;
  assign \#854 = \#843 ? \#389 : \u_stack_e1_q_2#0 ;
  assign \#855 = \#843 ? \#390 : \u_stack_e1_q_3#0 ;
  assign \#856 = \#843 ? \#391 : \u_stack_e1_q_4#0 ;
  assign \#857 = \#843 ? \#392 : \u_stack_e1_q_5#0 ;
  assign \#858 = \#843 ? \#393 : \u_stack_e1_q_6#0 ;
  assign \#859 = \#843 ? \#394 : \u_stack_e1_q_7#0 ;
  assign \#860 = \#843 ? \#395 : \u_stack_e1_q_8#0 ;
  assign \#861 = \#843 ? \#397 : \u_stack_e1_q_9#0 ;
  assign \#862 = \#843 ? \#385 : \u_stack_e1_q_10#0 ;
  assign \#863 = \#843 ? \#387 : \u_stack_e1_q_11#0 ;
  assign \#864 = \#842 ? \#383 : \u_stack_e0_q_0#0 ;
  assign \#865 = \#842 ? \#384 : \u_stack_e0_q_1#0 ;
  assign \#866 = \#842 ? \#389 : \u_stack_e0_q_2#0 ;
  assign \#867 = \#842 ? \#390 : \u_stack_e0_q_3#0 ;
  assign \#868 = \u_stack_ptr_0#0 ^ 1'b1;
  assign \#869 = \#822 ? 1'b0 : \#868 ;
  assign \#870 = \#348 ? \#869 : \u_stack_ptr_0#0 ;
  assign \#871 = \#347 ? \#824 : \#870 ;
  assign \#872 = \u_stack_ptr_0#1 ^ \#817 ;
  assign \#873 = \#822 ? 1'b1 : \#872 ;
  assign \#874 = \#348 ? \#873 : \u_stack_ptr_0#1 ;
  assign \#875 = \#347 ? \#827 : \#874 ;
  // flip-flops
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#0 <= 1'b0;
    else
      \u_acc_acc_0#0 <= \#477 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#1 <= 1'b0;
    else
      \u_acc_acc_0#1 <= \#493 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#2 <= 1'b0;
    else
      \u_acc_acc_0#2 <= \#509 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_acc_acc_0#3 <= 1'b0;
    else
      \u_acc_acc_0#3 <= \#529 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \cy#0 <= 1'b0;
    else
      \cy#0 <= \#524 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \halted#0 <= 1'b0;
    else
      \halted#0 <= \#368 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_0#0 <= 1'b0;
    else
      \ir_q_0#0 <= \#355 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_1#0 <= 1'b0;
    else
      \ir_q_1#0 <= \#356 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_2#0 <= 1'b0;
    else
      \ir_q_2#0 <= \#357 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_3#0 <= 1'b0;
    else
      \ir_q_3#0 <= \#358 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_4#0 <= 1'b0;
    else
      \ir_q_4#0 <= \#359 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_5#0 <= 1'b0;
    else
      \ir_q_5#0 <= \#360 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_6#0 <= 1'b0;
    else
      \ir_q_6#0 <= \#361 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \ir_q_7#0 <= 1'b0;
    else
      \ir_q_7#0 <= \#362 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#0 <= 1'b0;
    else
      \rom_addr#0 <= \#757 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#1 <= 1'b0;
    else
      \rom_addr#1 <= \#762 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#10 <= 1'b0;
    else
      \rom_addr#10 <= \#807 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#11 <= 1'b0;
    else
      \rom_addr#11 <= \#812 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#2 <= 1'b0;
    else
      \rom_addr#2 <= \#767 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#3 <= 1'b0;
    else
      \rom_addr#3 <= \#772 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#4 <= 1'b0;
    else
      \rom_addr#4 <= \#777 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#5 <= 1'b0;
    else
      \rom_addr#5 <= \#782 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#6 <= 1'b0;
    else
      \rom_addr#6 <= \#787 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#7 <= 1'b0;
    else
      \rom_addr#7 <= \#792 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#8 <= 1'b0;
    else
      \rom_addr#8 <= \#797 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \rom_addr#9 <= 1'b0;
    else
      \rom_addr#9 <= \#802 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \phase#0 <= 1'b0;
    else
      \phase#0 <= \#349 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_0#0 <= 1'b0;
    else
      \u_regs_r0_q_0#0 <= \#660 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_1#0 <= 1'b0;
    else
      \u_regs_r0_q_1#0 <= \#661 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_2#0 <= 1'b0;
    else
      \u_regs_r0_q_2#0 <= \#662 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r0_q_3#0 <= 1'b0;
    else
      \u_regs_r0_q_3#0 <= \#663 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_0#0 <= 1'b0;
    else
      \u_regs_r10_q_0#0 <= \#670 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_1#0 <= 1'b0;
    else
      \u_regs_r10_q_1#0 <= \#671 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_2#0 <= 1'b0;
    else
      \u_regs_r10_q_2#0 <= \#672 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r10_q_3#0 <= 1'b0;
    else
      \u_regs_r10_q_3#0 <= \#673 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_0#0 <= 1'b0;
    else
      \u_regs_r11_q_0#0 <= \#675 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_1#0 <= 1'b0;
    else
      \u_regs_r11_q_1#0 <= \#676 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_2#0 <= 1'b0;
    else
      \u_regs_r11_q_2#0 <= \#677 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r11_q_3#0 <= 1'b0;
    else
      \u_regs_r11_q_3#0 <= \#678 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_0#0 <= 1'b0;
    else
      \u_regs_r12_q_0#0 <= \#680 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_1#0 <= 1'b0;
    else
      \u_regs_r12_q_1#0 <= \#681 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_2#0 <= 1'b0;
    else
      \u_regs_r12_q_2#0 <= \#682 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r12_q_3#0 <= 1'b0;
    else
      \u_regs_r12_q_3#0 <= \#683 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_0#0 <= 1'b0;
    else
      \u_regs_r13_q_0#0 <= \#685 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_1#0 <= 1'b0;
    else
      \u_regs_r13_q_1#0 <= \#686 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_2#0 <= 1'b0;
    else
      \u_regs_r13_q_2#0 <= \#687 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r13_q_3#0 <= 1'b0;
    else
      \u_regs_r13_q_3#0 <= \#688 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_0#0 <= 1'b0;
    else
      \u_regs_r14_q_0#0 <= \#690 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_1#0 <= 1'b0;
    else
      \u_regs_r14_q_1#0 <= \#691 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_2#0 <= 1'b0;
    else
      \u_regs_r14_q_2#0 <= \#692 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r14_q_3#0 <= 1'b0;
    else
      \u_regs_r14_q_3#0 <= \#693 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_0#0 <= 1'b0;
    else
      \u_regs_r15_q_0#0 <= \#695 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_1#0 <= 1'b0;
    else
      \u_regs_r15_q_1#0 <= \#696 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_2#0 <= 1'b0;
    else
      \u_regs_r15_q_2#0 <= \#697 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r15_q_3#0 <= 1'b0;
    else
      \u_regs_r15_q_3#0 <= \#698 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_0#0 <= 1'b0;
    else
      \u_regs_r1_q_0#0 <= \#665 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_1#0 <= 1'b0;
    else
      \u_regs_r1_q_1#0 <= \#666 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_2#0 <= 1'b0;
    else
      \u_regs_r1_q_2#0 <= \#667 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r1_q_3#0 <= 1'b0;
    else
      \u_regs_r1_q_3#0 <= \#668 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_0#0 <= 1'b0;
    else
      \u_regs_r2_q_0#0 <= \#700 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_1#0 <= 1'b0;
    else
      \u_regs_r2_q_1#0 <= \#701 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_2#0 <= 1'b0;
    else
      \u_regs_r2_q_2#0 <= \#702 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r2_q_3#0 <= 1'b0;
    else
      \u_regs_r2_q_3#0 <= \#703 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_0#0 <= 1'b0;
    else
      \u_regs_r3_q_0#0 <= \#705 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_1#0 <= 1'b0;
    else
      \u_regs_r3_q_1#0 <= \#706 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_2#0 <= 1'b0;
    else
      \u_regs_r3_q_2#0 <= \#707 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r3_q_3#0 <= 1'b0;
    else
      \u_regs_r3_q_3#0 <= \#708 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_0#0 <= 1'b0;
    else
      \u_regs_r4_q_0#0 <= \#710 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_1#0 <= 1'b0;
    else
      \u_regs_r4_q_1#0 <= \#711 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_2#0 <= 1'b0;
    else
      \u_regs_r4_q_2#0 <= \#712 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r4_q_3#0 <= 1'b0;
    else
      \u_regs_r4_q_3#0 <= \#713 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_0#0 <= 1'b0;
    else
      \u_regs_r5_q_0#0 <= \#715 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_1#0 <= 1'b0;
    else
      \u_regs_r5_q_1#0 <= \#716 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_2#0 <= 1'b0;
    else
      \u_regs_r5_q_2#0 <= \#717 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r5_q_3#0 <= 1'b0;
    else
      \u_regs_r5_q_3#0 <= \#718 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_0#0 <= 1'b0;
    else
      \u_regs_r6_q_0#0 <= \#720 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_1#0 <= 1'b0;
    else
      \u_regs_r6_q_1#0 <= \#721 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_2#0 <= 1'b0;
    else
      \u_regs_r6_q_2#0 <= \#722 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r6_q_3#0 <= 1'b0;
    else
      \u_regs_r6_q_3#0 <= \#723 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_0#0 <= 1'b0;
    else
      \u_regs_r7_q_0#0 <= \#725 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_1#0 <= 1'b0;
    else
      \u_regs_r7_q_1#0 <= \#726 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_2#0 <= 1'b0;
    else
      \u_regs_r7_q_2#0 <= \#727 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r7_q_3#0 <= 1'b0;
    else
      \u_regs_r7_q_3#0 <= \#728 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_0#0 <= 1'b0;
    else
      \u_regs_r8_q_0#0 <= \#730 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_1#0 <= 1'b0;
    else
      \u_regs_r8_q_1#0 <= \#731 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_2#0 <= 1'b0;
    else
      \u_regs_r8_q_2#0 <= \#732 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r8_q_3#0 <= 1'b0;
    else
      \u_regs_r8_q_3#0 <= \#733 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_0#0 <= 1'b0;
    else
      \u_regs_r9_q_0#0 <= \#735 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_1#0 <= 1'b0;
    else
      \u_regs_r9_q_1#0 <= \#736 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_2#0 <= 1'b0;
    else
      \u_regs_r9_q_2#0 <= \#737 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_regs_r9_q_3#0 <= 1'b0;
    else
      \u_regs_r9_q_3#0 <= \#738 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_0#0 <= 1'b0;
    else
      \u_stack_e0_q_0#0 <= \#864 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_1#0 <= 1'b0;
    else
      \u_stack_e0_q_1#0 <= \#865 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_10#0 <= 1'b0;
    else
      \u_stack_e0_q_10#0 <= \#850 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_11#0 <= 1'b0;
    else
      \u_stack_e0_q_11#0 <= \#851 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_2#0 <= 1'b0;
    else
      \u_stack_e0_q_2#0 <= \#866 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_3#0 <= 1'b0;
    else
      \u_stack_e0_q_3#0 <= \#867 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_4#0 <= 1'b0;
    else
      \u_stack_e0_q_4#0 <= \#844 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_5#0 <= 1'b0;
    else
      \u_stack_e0_q_5#0 <= \#845 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_6#0 <= 1'b0;
    else
      \u_stack_e0_q_6#0 <= \#846 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_7#0 <= 1'b0;
    else
      \u_stack_e0_q_7#0 <= \#847 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_8#0 <= 1'b0;
    else
      \u_stack_e0_q_8#0 <= \#848 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e0_q_9#0 <= 1'b0;
    else
      \u_stack_e0_q_9#0 <= \#849 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_0#0 <= 1'b0;
    else
      \u_stack_e1_q_0#0 <= \#852 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_1#0 <= 1'b0;
    else
      \u_stack_e1_q_1#0 <= \#853 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_10#0 <= 1'b0;
    else
      \u_stack_e1_q_10#0 <= \#862 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_11#0 <= 1'b0;
    else
      \u_stack_e1_q_11#0 <= \#863 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_2#0 <= 1'b0;
    else
      \u_stack_e1_q_2#0 <= \#854 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_3#0 <= 1'b0;
    else
      \u_stack_e1_q_3#0 <= \#855 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_4#0 <= 1'b0;
    else
      \u_stack_e1_q_4#0 <= \#856 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_5#0 <= 1'b0;
    else
      \u_stack_e1_q_5#0 <= \#857 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_6#0 <= 1'b0;
    else
      \u_stack_e1_q_6#0 <= \#858 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_7#0 <= 1'b0;
    else
      \u_stack_e1_q_7#0 <= \#859 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_8#0 <= 1'b0;
    else
      \u_stack_e1_q_8#0 <= \#860 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e1_q_9#0 <= 1'b0;
    else
      \u_stack_e1_q_9#0 <= \#861 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_0#0 <= 1'b0;
    else
      \u_stack_e2_q_0#0 <= \#829 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_1#0 <= 1'b0;
    else
      \u_stack_e2_q_1#0 <= \#830 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_10#0 <= 1'b0;
    else
      \u_stack_e2_q_10#0 <= \#839 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_11#0 <= 1'b0;
    else
      \u_stack_e2_q_11#0 <= \#840 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_2#0 <= 1'b0;
    else
      \u_stack_e2_q_2#0 <= \#831 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_3#0 <= 1'b0;
    else
      \u_stack_e2_q_3#0 <= \#832 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_4#0 <= 1'b0;
    else
      \u_stack_e2_q_4#0 <= \#833 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_5#0 <= 1'b0;
    else
      \u_stack_e2_q_5#0 <= \#834 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_6#0 <= 1'b0;
    else
      \u_stack_e2_q_6#0 <= \#835 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_7#0 <= 1'b0;
    else
      \u_stack_e2_q_7#0 <= \#836 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_8#0 <= 1'b0;
    else
      \u_stack_e2_q_8#0 <= \#837 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_e2_q_9#0 <= 1'b0;
    else
      \u_stack_e2_q_9#0 <= \#838 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_ptr_0#0 <= 1'b0;
    else
      \u_stack_ptr_0#0 <= \#871 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \u_stack_ptr_0#1 <= 1'b0;
    else
      \u_stack_ptr_0#1 <= \#875 ;
  // outputs
  assign \rom_addr = {\rom_addr#11 , \rom_addr#10 , \rom_addr#9 , \rom_addr#8 , \rom_addr#7 , \rom_addr#6 , \rom_addr#5 , \rom_addr#4 , \rom_addr#3 , \rom_addr#2 , \rom_addr#1 , \rom_addr#0 };
  assign \dbg = {\#530 , \#510 , \#494 , \#478 };
  assign \cy = \cy#0 ;
  assign \halted = \halted#0 ;
  assign \phase = \phase#0 ;
endmodule
