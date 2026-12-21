# Thuyết minh dự án Cash Flow cá nhân

# **Khái niệm cốt lõi, cách tự xây dựng và phạm vi hợp tác**

Phiên bản: Bản thảo thảo luận v1.0　Ngày: 21/12/2026

Tài liệu này giúp những người bạn tham gia dự án có chung một cách hiểu trước khi bắt đầu phát triển: chúng ta muốn làm một công cụ giúp ghi chép dễ dàng sau mỗi lần chi tiêu, và khi cần thì xem được rõ ràng tình hình tài chính cá nhân. File Excel hiện có là tài liệu tham khảo quan trọng về cấu trúc phân tích. Sản phẩm sau này nên giữ lại các nội dung cốt lõi như ngân sách, phân loại thu chi, kết chuyển số dư và tài sản – nợ phải trả, đồng thời giảm bớt việc sắp xếp thủ công và nhập liệu trùng lặp.

Tài liệu lần lượt trình bày: dòng tiền là gì, bảng tính cũ thể hiện điều gì, cách xây dựng hệ thống ghi chép của riêng mình, và cách ghi chép được chuyển thành phân tích và giao diện. Các quy trình, trường dữ liệu và kế hoạch theo giai đoạn trong tài liệu là đề xuất sản phẩm cần cùng nhau thảo luận; các con số minh họa không phản ánh tình hình tài chính thật của người khởi xướng dự án. Tài liệu dùng cho mục đích quản lý cá nhân và trao đổi về sản phẩm, không liên quan đến quy định khai báo thuế.

# **1. Xuất phát điểm và mục tiêu chung của dự án**

## **1.1 Vấn đề thực tế cần giải quyết**

Chi tiêu thường phát sinh trong các tình huống sinh hoạt như ăn uống, đi lại, mua sắm. Nếu mỗi lần đều phải mở bảng tính, tìm ngày, xác định danh mục, điền số tiền, rồi lại tự làm thống kê theo tuần và theo tháng, thì rất khó duy trì việc ghi chép. Đến lúc muốn phân tích, dữ liệu lại có thể không đầy đủ hoặc phải sắp xếp lại từ đầu.

Dự án muốn đơn giản hóa thao tác hằng ngày thành: mở ứng dụng trên điện thoại, nhập một khoản thu/chi, xác nhận nhanh rồi lưu. Việc phân loại, tổng hợp, kết chuyển và vẽ biểu đồ do hệ thống đảm nhận. Cần cân nhắc đồng thời tính chính xác và sự tiện lợi: kết quả nhận diện không chắc chắn phải cho phép bổ sung và chỉnh sửa, không được âm thầm đoán.

## **1.2 Những câu hỏi mà công cụ cuối cùng cần trả lời**

| Mối quan tâm | Câu hỏi người dùng muốn biết | Kết quả tương ứng |
| :---- | :---- | :---- |
| Chi tiêu hằng ngày | Tuần này, tháng này tiền chủ yếu tiêu vào đâu? | Danh mục, chi tiết và xu hướng |
| Cơ cấu thu chi | Tiền mình kiếm được có đủ trang trải chi tiêu hằng ngày không? | So sánh thu nhập với chi tiêu cá nhân |
| Thời điểm dòng tiền | Khi tiền nhà bị trừ trước, lương về sau, khoảng giữa có đủ tiền không? | Dự báo số dư tiền mặt theo ngày hoặc theo tuần |
| Thực hiện ngân sách | Chi tiêu thực tế chênh lệch bao nhiêu so với kế hoạch? | Đối chiếu ngân sách và thực tế |
| Số dư lũy kế | Tiền còn lại tháng trước được chuyển sang tháng này như thế nào? | Đầu kỳ, biến động trong kỳ, cuối kỳ và kết chuyển |
| Tình hình tài chính | Mình có bao nhiêu, người khác nợ mình bao nhiêu, mình nợ bao nhiêu? | Tài sản, nợ phải trả và tài sản ròng |

## **1.3 Định nghĩa dự án trong một câu**

Một công cụ quản lý tài chính cá nhân lấy một lần ghi chép đơn giản làm điểm khởi đầu, rồi tự động dùng cùng một giao dịch đó cho phân tích chi tiêu, dòng tiền tài khoản, so sánh ngân sách và cập nhật tài sản – nợ phải trả.

# **2. Cash Flow gồm những khái niệm cơ bản nào**

## **2.1 Dòng tiền: trong một khoảng thời gian, tiền thực sự vào ra như thế nào**

Cash Flow trong tiếng Trung thường gọi là 现金流 (dòng tiền), tiếng Hàn là 현금흐름. Nó quan tâm đồng thời đến số tiền, chiều (vào hay ra) và thời điểm. Ví dụ, khách hàng hứa trả phí dịch thuật không có nghĩa là tài khoản ngân hàng đã nhận được tiền; ngày tiền về tài khoản mới quyết định khi nào tiền mặt tăng lên.

Ngân sách dòng tiền cá nhân đặc biệt cần chú ý đến quan hệ thời gian giữa ngày thu nhập về tài khoản và ngày đến hạn các hóa đơn. Dù tổng thu nhập cả tháng lớn hơn chi tiêu, vẫn có thể xảy ra tình trạng thiếu số dư trong một tuần nào đó. Về chiều thời gian này, có thể tham khảo giải thích về quản lý dòng tiền của Cục Bảo vệ Tài chính Người tiêu dùng Hoa Kỳ (CFPB). [\[Nguồn 1\]](https://www.consumerfinance.gov/an-essential-guide-to-building-an-emergency-fund/)

Dự án đề xuất trước hết định nghĩa phạm vi quản lý tiền mặt gồm tiền mặt cá nhân, tài khoản ngân hàng có thể rút và số dư ví đã thỏa thuận đưa vào. Tiền đặt cọc nhà, thù lao chưa về tài khoản và khoản đầu tư đang nắm giữ được liệt kê riêng là tài sản khác, tránh bị nhầm là tiền có thể dùng để thanh toán ngay hôm nay. Cụ thể đưa những tài khoản nào vào do người dùng xác định rõ khi khởi tạo.

## **2.2 Sáu cặp khái niệm dễ nhầm lẫn nhất**

| Khái niệm | Ý nghĩa | Ví dụ và điểm khác biệt |
| :---- | :---- | :---- |
| Dòng tiền vào và thu nhập | Dòng tiền vào nghĩa là tiền mặt có thể quản lý tăng lên; thu nhập nghĩa là nhận được nguồn lực như lương, thù lao lao động | Vay được 200.000 won sẽ có dòng tiền vào, đồng thời tăng nợ phải trả, không thể coi là kiếm được 200.000 |
| Dòng tiền ra và chi tiêu | Dòng tiền ra nghĩa là tiền mặt có thể quản lý giảm đi; chi tiêu nghĩa là khoản chi cho sinh hoạt hoặc dịch vụ của bản thân | Cho bạn mượn 100.000 làm tiền mặt giảm, nhưng tạo thành khoản phải thu, không nên tính thẳng là chi tiêu cá nhân |
| Số dư và biến động trong kỳ | Số dư là lượng tồn tại một thời điểm; dòng tiền thuần là biến động trong kỳ | Số dư tài khoản 1.000.000 không có nghĩa là thu nhập tháng này là 1.000.000 |
| Ngân sách và thực tế | Ngân sách là kế hoạch lập trước; thực tế là ghi chép đã phát sinh | Ngân sách ăn uống 300.000, chi thực tế 330.000, cần giữ cả hai và hiển thị vượt 30.000 |
| Phải thu và đã thu | Phải thu là tiền người khác phải trả cho mình; chỉ khi đã thu thì tiền mặt mới tăng | Phí dịch thuật đã làm xong nhưng chưa về tài khoản có thể ghi là phải thu hoặc chờ về |
| Tiền mặt và tài sản ròng | Tiền mặt là một phần của khả năng thanh toán; tài sản ròng là tài sản trừ nợ phải trả | Sau khi mua sắm bằng thẻ tín dụng, số dư ngân hàng có thể chưa đổi, nhưng nợ tăng, tài sản ròng giảm |

## **2.3 Ba góc nhìn liên quan với nhau**

Góc nhìn chi tiêu: theo ngày phát sinh chi tiêu hoặc dịch vụ, xem bản thân đã mua gì, thuộc loại nào. Dùng thẻ tín dụng mua bữa trưa, dù chưa trả nợ thẻ, vẫn đã phát sinh chi tiêu.

Góc nhìn tiền mặt: theo ngày thu/chi tiền thực tế, xem tài khoản tiền mặt tăng giảm. Khi trả nợ thẻ tín dụng, tài khoản ngân hàng giảm, cần đưa vào dòng tiền. Ngày mua hàng mà tài khoản ngân hàng chưa bị trừ thì ngày đó không được bịa ra dòng tiền ra từ ngân hàng.

Góc nhìn tài sản – nợ phải trả: tại một thời điểm nhất định, xem các tài sản như tiền mặt, tiền cọc, khoản phải thu, cùng các khoản nợ như dư nợ thẻ tín dụng phải trả, tiền vay. Tài sản ròng cá nhân = Tổng tài sản − Tổng nợ phải trả.

Ba góc nhìn này phải cho ra kết quả từ các bản ghi có liên kết với nhau. Giao diện phải ghi rõ cách tính, không được dùng "chi tiêu cá nhân", "dòng tiền ra" và "số tiền còn lại trong tháng" như thể là cùng một chỉ số.

## **2.4 Các quan hệ tính toán cơ bản nhất**

| Chỉ số | Cách tính hoặc giải thích |
| :---- | :---- |
| Dòng tiền thuần trong kỳ | Dòng tiền vào − dòng tiền ra trong phạm vi được tính của kỳ này; chuyển khoản nội bộ triệt tiêu nhau ở cấp tổng thể |
| Số dư tiền mặt cuối kỳ | Số dư tiền mặt đầu kỳ + dòng tiền thuần trong kỳ; khi quy đổi nhiều loại tiền thì liệt kê riêng ảnh hưởng của tỷ giá |
| Số dư đầu kỳ sau | Bằng số dư cuối kỳ trước; loại tiền và phạm vi tài khoản thống kê phải nhất quán |
| Chi tiêu cá nhân thuần | Chi tiêu cá nhân đã xác nhận − khoản hoàn tiền tương ứng; hiển thị theo quy tắc phân bổ hoàn tiền đã thỏa thuận |
| Hạn mức ngân sách còn lại | Ngân sách danh mục − chi tiêu thực tế của danh mục đó; giá trị âm nghĩa là vượt ngân sách |
| Tài sản ròng | Tổng tài sản − tổng nợ phải trả tại cùng một thời điểm; các loại tiền khác nhau cần quy đổi trước theo cách tính rõ ràng |

Báo cáo lưu chuyển tiền tệ của doanh nghiệp thường phân loại theo hoạt động kinh doanh, đầu tư và tài chính; có thể tham khảo phần giới thiệu IAS 7 của IFRS Foundation. [\[Nguồn 2\]](https://www.ifrs.org/issued-standards/list-of-standards/ias-7-statement-of-cash-flows/) Dự án có thể mượn tư duy phân biệt tính chất dòng tiền này, nhưng danh mục và giao diện cho người dùng cá nhân hằng ngày sẽ do những người tham gia cùng thiết kế, không bắt người dùng phải học báo cáo tài chính doanh nghiệp mới ghi chép được.

# **3. Bảng tính hiện có trở thành nền tảng phân tích của dự án như thế nào**

## **3.1 Giữ lại các module cốt lõi ban đầu**

| Phần trong bảng cũ | Ý tưởng đã thể hiện | Vị trí tương ứng trong sản phẩm sau này |
| :---- | :---- | :---- |
| 고유소비 | Ngân sách cơ bản cho tiền nhà, viễn thông, đi lại, giáo dục, sinh hoạt phí, bảo hiểm y tế | Ngân sách danh mục hằng tháng và hóa đơn cố định |
| 특정소비 | Các khoản đặc biệt như tiền thu hồi, tiền cho mượn, tiền vào tài khoản | Phân biệt theo tính chất thành các sự kiện như vay/trả, trả hộ, hoàn tiền |
| 가계부 | Chi tiết chi tiêu và tổng phụ sắp xếp theo đơn vị tuần | Danh sách giao dịch thống nhất, có thể chuyển xem theo tuần hoặc theo tháng |
| cash flow | So sánh thu nhập và chi tiêu theo tháng | Bảng dòng tiền hằng tháng và phân tích thu chi |
| 이월 | Số dư chuyển tiếp sang tháng sau | Đầu kỳ, cuối kỳ và kết chuyển tự động |
| Balance shect | Khái niệm tiền mặt, khoản phải thu, nợ phải trả, vốn | Tổng quan tài sản – nợ phải trả; phía cá nhân ưu tiên hiển thị tài sản ròng |

Trong bảng cũ, thu nhập gồm làm thêm, học bổng, v.v.; danh mục chi tiêu gồm tiền nhà, viễn thông, đi lại, giáo dục, sinh hoạt phí và bảo hiểm y tế. Những danh mục này là điểm xuất phát của dự án. Sau này nên xác nhận ranh giới trên cơ sở giữ thói quen sử dụng, chứ không thay ngay bằng một hệ thống hoàn toàn xa lạ.

## **3.2 "Sinh hoạt phí" cần xác định rõ cấp cha và cấp con**

Đề xuất giữ "sinh hoạt phí" làm danh mục cấp cha, bên dưới đặt các danh mục con như ăn uống, cà phê – đồ uống, đồ dùng hằng ngày, giải trí, quần áo. Như vậy bảng tổng hằng tháng vẫn thấy được tổng sinh hoạt phí quen thuộc, còn khi phân tích thì có thể mở rộng ra xem chi tiết.

Mỗi khoản chi chỉ được tính một lần. Tổng sinh hoạt phí được cộng từ các danh mục con; khi tính tổng toàn bộ chi tiêu, cần cộng các danh mục cấp 1 không chồng lấn nhau, không được cộng đồng thời tổng sinh hoạt phí và toàn bộ danh mục con của nó. Các danh mục con cụ thể và ranh giới của chúng vẫn đang chờ thảo luận.

## **3.3 Quan hệ giữa bảng gốc và sản phẩm tương lai**

File Excel hiện có phù hợp làm tham khảo cấu trúc báo cáo. Sau này, các ghi chép nên đi vào một danh sách chi tiết thống nhất, hệ thống tự tạo bảng tuần, bảng tháng và biểu đồ theo ngày và danh mục, không bắt người dùng mỗi tuần phải tự tạo thêm hai cột.

Trong bảng cũ cần phân biệt trước số thực tế, số ngân sách và các giá trị minh họa cho các tháng tương lai. Những con số giữ chỗ thay đổi liên tục, các khoản thu chi đặc biệt chưa được giải thích, và quan hệ quy đổi nhân dân tệ ở cuối bảng đều không thể nhập thẳng vào như giao dịch lịch sử đã xác minh. Việc chuyển dữ liệu lịch sử nên là một công việc riêng, không ảnh hưởng đến việc xây dựng trước một cách ghi chép mới đúng đắn.

# **4. Cách xây dựng Cash Flow của riêng mình**

## **Bước 1: Chọn mốc bắt đầu quản lý và phạm vi tài khoản**

Chọn một ngày bắt đầu, ví dụ ngày 1 của một tháng nào đó. Liệt kê các tài khoản ngân hàng, tiền mặt và ví cần theo dõi từ ngày đó, ghi riêng loại tiền và số dư đầu kỳ của từng cái. Thẻ tín dụng được xử lý như tài khoản nợ phải trả, không gộp lẫn với số dư tiền mặt của thẻ ngân hàng.

Số dư đầu kỳ chỉ là số tiền đã có khi bắt đầu ghi chép, không tính là thu nhập mới của tháng đó. Chuyển tiền từ thẻ ngân hàng sang tài khoản tiết kiệm của chính mình cũng không vì thế mà phát sinh chi tiêu cá nhân. Một khi phạm vi đã xác định thì phải giữ nhất quán; khi thêm tài khoản mới về sau, cần nói rõ đầu kỳ được nối tiếp như thế nào.

## **Bước 2: Ghi lại tài sản và nợ phải trả đã có tại mốc bắt đầu**

Liệt kê tiền mặt, tiền cọc nhà, khoản phải thu, dư nợ thẻ tín dụng chưa trả và các khoản vay khác đã có vào ngày bắt đầu. Với khoản phải thu và nợ phải trả, nên ghi đối tượng, số tiền, loại tiền, thời gian dự kiến thanh toán và số dư chưa tất toán.

Các khoản chi bằng thẻ tín dụng phát sinh trước ngày bắt đầu thì phần chưa trả được tính vào nợ phải trả đầu kỳ, không tính lại vào chi tiêu tháng này. Khi trả nợ sau ngày bắt đầu, cập nhật tiền mặt và nợ phải trả. Như vậy tránh được việc coi nợ cũ là chi tiêu mới.

## **Bước 3: Lập ngân sách cơ bản và lịch hóa đơn**

Tiếp tục dùng các danh mục cấp 1 như tiền nhà, viễn thông, đi lại, giáo dục, sinh hoạt phí, bảo hiểm y tế, và đặt ngân sách cho mỗi tháng. Ngân sách là giá trị kế hoạch, còn chi tiêu thực tế được tổng hợp tự động từ danh sách chi tiết.

Đồng thời đánh dấu ngày dự kiến thanh toán. Tiền nhà có thể cố định hằng tháng, phí viễn thông và đi lại có thể dao động, học phí có thể đóng tập trung theo học kỳ. Tính cố định, tần suất phát sinh và danh mục chi tiêu là các chiều khác nhau: một khoản chi giáo dục có thể là khoản chi lớn bất thường, không cần vì thế mà đổi danh mục chi tiêu.

Với các khoản đóng theo năm hoặc theo học kỳ, có thể đặt thêm mục tiêu để dành riêng. Số tiền để dành mỗi tháng cho học phí thuộc về sắp xếp ngân sách; chỉ khi thực sự thanh toán hoặc có di chuyển tiền giữa các tài khoản thì mới tạo thành giao dịch tương ứng, không được dựa vào kế hoạch để dành mà tạo ra khoản chi thật.

## **Bước 4: Lập danh sách thu nhập và khoản chờ về**

Phân biệt thu nhập ổn định và thu nhập không định kỳ, ví dụ làm thêm, dịch thuật, phiên dịch, học bổng. Thu nhập đã về tài khoản đi vào dòng tiền thực tế; số tiền chưa nhận được thì giữ ở dạng bản ghi chờ về.

Với thù lao làm tự do (freelance), có thể ghi ngày hoàn thành dịch vụ, ngày dự kiến nhận tiền và ngày nhận tiền thực tế. Tùy thỏa thuận giữa hai bên, khoản tiền đã hình thành quyền thu rõ ràng có thể ghi là phải thu; còn công việc chỉ là có thể sẽ nhận được thì thuộc về dự báo, không được ghi thẳng là tài sản đã xác nhận hoặc thu nhập thực tế.

## **Bước 5: Mỗi sự kiện chỉ nhập một lần**

Sau khi chi tiêu, nhập số tiền và mô tả ngắn, hệ thống tự bổ sung ngày mặc định và danh mục thường dùng. Phương thức thanh toán, có phải trả hộ hay không, có hoàn tiền hay không… sẽ ảnh hưởng đến kết quả thống kê, nên cần có các trường rõ ràng khi cần đến.

"Nhập một lần" nghĩa là người dùng không phải chép lại nhiều lần; phía hệ thống có thể tạo ra các biến động chi tiêu, tài khoản và công nợ liên kết với nhau. Các sự kiện phức tạp nên có lối vào riêng, không được lấy các từ khóa như "chuyển khoản", "trả nợ" làm lý do để loại khỏi thống kê một cách vô điều kiện.

## **Bước 6: Hình thành thói quen kiểm tra hằng tuần và hằng tháng**

Mỗi tuần xem các bản ghi chờ xác nhận danh mục, giao dịch bị sót, tiền trả hộ chưa thu lại và các hóa đơn sắp tới. Mỗi tháng đối chiếu số dư thực tế của từng tài khoản với số dư trên ghi chép, xác nhận việc thực hiện ngân sách, và chuyển số dư cuối kỳ sang kỳ sau.

Khi phát hiện chênh lệch số dư, trước tiên kiểm tra ghi sót, ghi trùng, phí giao dịch, hoàn tiền và ngày ghi nhận. Khoản chênh lệch thực sự không truy được nguồn gốc có thể xử lý bằng một bản ghi "điều chỉnh số dư" riêng, kèm lý do, tránh ngụy trang thành thu nhập hoặc chi tiêu.

## **Bước 7: Dùng ghi chép thực tế để dự báo tương lai**

Dự báo lấy số dư tiền mặt hiện tại làm điểm xuất phát, theo từng ngày cộng các khoản dự kiến về và trừ các khoản dự kiến phải trả, ra số dư dự kiến cho mỗi ngày hoặc mỗi tuần trong tương lai. Dự báo phải đánh dấu giả định và mức độ không chắc chắn; sau khi thực tế phát sinh thì xác nhận hoặc liên kết lại, tránh tính trùng giữa dự kiến và thực tế.

Điều quan trọng nhất mà dự báo số dư cần thể hiện là "vào một ngày nào đó trong tương lai, thấp nhất sẽ còn bao nhiêu", chứ không chỉ là cuối tháng còn bao nhiêu. Nếu tiền nhà trả vào ngày 5 còn thù lao về vào ngày 20, thì cuối tháng dương cũng không chứng tỏ ngày 5 chắc chắn đủ tiền.

# **5. Nên thiết kế phân loại như thế nào**

## **5.1 Dùng các chiều khác nhau để trả lời các câu hỏi khác nhau**

| Chiều phân loại | Câu hỏi cần trả lời | Ví dụ |
| :---- | :---- | :---- |
| Tính chất giao dịch | Sự kiện này là gì? | Thu nhập, chi tiêu bản thân, hoàn tiền, chuyển khoản nội bộ, đi vay, cho vay, trả nợ, thu lại tiền trả hộ |
| Mục đích chi tiêu | Bản thân dùng tiền vào việc gì? | Tiền nhà, viễn thông, đi lại, giáo dục, sinh hoạt phí, bảo hiểm y tế |
| Mức độ ổn định | Khoản chi này có đều đặn không? | Cố định, dao động, không định kỳ |
| Trạng thái thời gian | Bản ghi này đã phát sinh chưa? | Kế hoạch, chờ về, đã phát sinh, đã tất toán, đã hủy |
| Vị trí tiền | Tiền nằm ở tài khoản nào? | Tài khoản ngân hàng A, tiền mặt, ví, thẻ tín dụng |
| Quan hệ công nợ | Có liên quan đến tiền của người khác không? | Tự chịu, trả hộ bạn, chia chung, chờ được hoàn lại |

Các chiều này có thể tồn tại song song. Ví dụ "dùng thẻ tín dụng trả phí viễn thông tháng này" đồng thời mang danh mục viễn thông, tính định kỳ, tài khoản thẻ tín dụng và trạng thái đã chi tiêu nhưng chưa trả nợ. Chỉ dùng một danh mục duy nhất thì rất khó thể hiện đầy đủ.

## **5.2 Đề xuất giữ cấu trúc thu chi cấp 1**

Thu nhập: làm thêm hoặc lương, dịch thuật, phiên dịch, học bổng, thu nhập đã xác nhận khác. Tiền đi vay và tiền thu hồi khoản phải thu được liệt kê riêng, tránh diễn giải mọi dòng tiền vào đều là thu nhập.

Chi tiêu cá nhân: tiền nhà, viễn thông, đi lại, giáo dục, sinh hoạt phí, bảo hiểm y tế. Nếu khi dùng thực tế có các khoản chi khác hẳn với việc đóng phí bảo hiểm, như khám chữa bệnh, có thể thảo luận thêm danh mục cấp 1 "Y tế – sức khỏe" hoặc đặt danh mục con dưới sinh hoạt phí.

Công nợ – luân chuyển tiền: chuyển khoản giữa các tài khoản của mình, cho vay và thu hồi, đi vay và trả nợ, trả hộ và thu lại, đóng và nhận lại tiền cọc… Một số khoản có ảnh hưởng đến tiền mặt, nhưng không nên trộn thẳng vào bảng xếp hạng chi tiêu cá nhân.

## **5.3 Khi chưa chắc chắn thì cứ giữ bản ghi lại trước**

Bản ghi chưa xác định được danh mục sẽ vào mục "Chờ xác nhận", và bảng tổng quan hiển thị số lượng cùng số tiền của chúng. Chờ xác nhận không có nghĩa là không tính vào số dư: biến động tiền mặt đã xác định là phát sinh vẫn phải phản ánh vào tài khoản, chỉ là mục đích hoặc tính chất cần bổ sung sau. Còn bản ghi không xác định được là đã thực sự thanh toán hay chưa thì không thể coi thẳng là đã quyết toán.

# **6. Nên xử lý các sự kiện dễ tính sai như thế nào**

| Sự kiện | Phân tích chi tiêu | Tiền mặt và tài khoản | Tài sản – nợ phải trả |
| :---- | :---- | :---- | :---- |
| Trả bữa trưa 9.500 bằng thẻ ngân hàng hoặc tiền mặt | Chi tiêu ăn uống tăng 9.500 | Tiền mặt tương ứng giảm 9.500 | Tài sản ròng giảm 9.500 |
| Trả bữa trưa 9.500 bằng thẻ tín dụng | Ngày mua tính vào chi tiêu ăn uống 9.500 | Ngày đó tiền mặt ngân hàng không giảm | Nợ thẻ tín dụng tăng 9.500 |
| Trả gốc thẻ tín dụng nói trên 9.500 | Không tăng chi tiêu nữa | Ngày trả nợ, tiền mặt ngân hàng giảm 9.500 | Nợ thẻ tín dụng giảm 9.500 |
| Chuyển 100.000 từ thẻ ngân hàng A sang B của mình | Không tính chi tiêu | A giảm, B tăng; khi cả hai đều được quản lý thì tổng thể thuần bằng 0 | Tổng tài sản không đổi; phí giao dịch ghi riêng |
| Cho bạn mượn 100.000 | Không tính chi tiêu cá nhân | Tiền mặt giảm 100.000 | Khoản phải thu tăng 100.000 |
| Bạn trả lại khoản mượn trên | Không tính là thu nhập lao động hay lương mới | Tiền mặt tăng 100.000 | Khoản phải thu giảm 100.000 |
| Vay của bạn 200.000 | Không tính là thu nhập kiếm được | Tiền mặt tăng 200.000 | Nợ vay tăng 200.000 |
| Trả gốc khoản vay | Không tính chi tiêu cá nhân | Tiền mặt giảm | Nợ vay giảm; tiền lãi ghi riêng là khoản chi |
| Trả hộ bạn tiền ăn 30.000 | Phần bạn chịu không tính là chi tiêu của bản thân | Tiền mặt giảm 30.000 | Khoản phải thu từ bạn tăng 30.000 |
| Nhận lại khoản trả hộ tương ứng | Không tính là thu nhập cá nhân mới | Tiền mặt tăng | Khoản phải thu giảm tương ứng |
| Nhận tiền hoàn hàng | Khấu trừ vào khoản chi tương ứng theo quy tắc đã thỏa thuận | Hoàn về ngân hàng thì tiền mặt tăng; hoàn về thẻ tín dụng thì trước hết giảm nợ thẻ | Phải ghi lại nơi tiền hoàn về |
| Đóng tiền cọc nhà có thể hoàn lại | Không tính thẳng là chi phí tiền nhà | Tiền mặt giảm | Tài sản tiền cọc tăng; tiền mặt có thể chi dùng giảm |

Bảng này dùng cách tính đơn giản hóa, thuận tiện cho quản lý cá nhân. Hàng tiêu dùng thông thường không đưa vào định giá tài sản dài hạn; nếu muốn theo dõi đồ vật có giá trị cao, cần xác định riêng quy tắc ghi nhận và định giá tài sản.

## **6.1 Thẻ tín dụng: phải tách ngày chi tiêu và ngày trả nợ**

Nếu tháng 10 mua đồ, tháng 11 trả thẻ, thì phân tích chi tiêu tháng 10 phải thấy khoản mua, còn dòng tiền tháng 11 phải thấy khoản trả nợ thực tế. Cùng một khoản gốc không được tính vào chi tiêu ở cả hai tháng. Lãi, phí thẻ tín dụng và phí trả góp là các khoản chi riêng, không được bỏ qua cùng với tiền gốc.

Nếu chỉ ghi chép chi tiêu thì tạm thời có thể chưa theo dõi đầy đủ tài khoản; nhưng một khi giao diện tuyên bố hiển thị số dư tiền mặt và kết chuyển, thì bắt buộc phải xử lý đúng dư nợ thẻ tín dụng chưa trả và dòng tiền trả nợ.

## **6.2 Thanh toán chung: chỉ tính phần mình chịu là chi tiêu**

Ví dụ hai người ăn tổng cộng 60.000 won, mình trả bằng thẻ ngân hàng, mỗi người chịu 30.000. Hệ thống cần ghi: tiền mặt giảm 60.000, chi tiêu ăn uống của bản thân 30.000, phải thu từ bạn 30.000. Khi bạn trả tiền, tiền mặt tăng, khoản phải thu giảm, không làm tăng thu nhập kiếm được.

Vì vậy, chức năng trả hộ cần có "tổng tiền thanh toán", "phần bản thân chịu", "phần người khác chịu" và trạng thái tất toán, chứ không chỉ là một nhãn ghi chú.

## **6.3 Hoàn tiền: giữ liên kết giữa giao dịch mua và giao dịch hoàn**

Đề xuất báo cáo tiền mặt hiển thị theo ngày tiền hoàn thực tế về tài khoản; phân tích chi tiêu đồng thời giữ thông tin của giao dịch mua gốc và khoản hoàn. Với hoàn tiền khác tháng, có thể chọn khấu trừ chi tiêu vào tháng tiền về và ghi chú tháng mua gốc, hoặc cung cấp phân tích "xem lại theo tháng mua gốc". Phiên bản đầu tiên nên chọn một quy tắc mặc định và ghi chú rõ, tránh dùng lẫn trong cùng một báo cáo.

## **6.4 Nhiều loại tiền: tách ghi chép nguyên tệ và hiển thị quy đổi**

Won và nhân dân tệ phải giữ số tiền và tài khoản riêng, không được cộng thẳng với nhau. Nếu tổng tài sản cần quy đổi sang won, phải hiển thị đồng tiền cơ sở, chiều tỷ giá, giá trị, nguồn và ngày lấy tỷ giá. Phiên bản đầu có thể nhập tỷ giá thủ công, không cam kết tự động lấy tỷ giá.

Đổi tiền nên được xem là một nhóm giao dịch chuyển khoản liên kết, ví dụ tài khoản nhân dân tệ giảm 1.000 tệ, tài khoản won tăng theo số tiền thực tế đổi được; phí giao dịch ghi riêng. Biến động số dư quy đổi do tỷ giá thay đổi được giải thích riêng, không để bị hiểu nhầm là thu nhập mới hay chi tiêu mới.

## **6.5 Tiết kiệm: khác biệt giữa chuyển tiền và để dành tiền**

Chuyển từ tài khoản thanh toán của mình sang tài khoản tiết kiệm của mình, khi cả hai đều được quản lý, là di chuyển nội bộ, không phát sinh chi tiêu. Nhưng khoản tiền này có thể được đánh dấu là để dành cho một mục tiêu nào đó, nên không tính vào ngân sách tự do sử dụng hằng ngày.

Phải thể hiện đồng thời "tổng tất cả tài khoản tiền mặt" và "số tiền có thể tự do sắp xếp". Những hóa đơn đã được trừ khi tính số dư dự kiến tương lai thì không được trừ thêm lần nữa trong cùng một chỉ số.

# **7. Từ nhập liệu đơn giản đến dữ liệu đáng tin cậy**

## **7.1 Đề xuất cho nhập liệu hằng ngày**

Các bản ghi thông thường có thể chỉ cần nhập "ăn trưa 9500", "hôm qua cà phê 4800 tiền mặt", "nhận phí dịch thuật 350k". Hệ thống hiển thị kết quả nhận diện, người dùng xác nhận nhanh. Công nghệ nhận diện có thể chọn sau; hiện tại dự án trước hết xác định quy tắc nhập liệu và kiểm tra.

Giá trị mặc định có thể gồm ngày hôm nay, won và tài khoản thanh toán thường dùng, nhưng giao diện phải để người dùng nhìn thấy các mục mặc định hiện tại. Gặp các tình huống phức tạp như "hoàn 20k về thẻ tín dụng", "trả hộ bạn", "đổi nhân dân tệ", cần hiện ra các trường xác nhận phù hợp với sự kiện đó.

## **7.2 Nội dung dữ liệu đề xuất**

| Nội dung dữ liệu | Mục đích | Yêu cầu khi nhập hằng ngày |
| :---- | :---- | :---- |
| Mã bản ghi duy nhất, nội dung nhập gốc | Liên kết, sửa lỗi, chống trùng khi nhập dữ liệu | Hệ thống tạo và lưu giữ |
| Số tiền, loại tiền, tính chất giao dịch | Xác định chiều dòng tiền và cách thống kê | Bắt buộc rõ ràng; số tiền thống nhất là số dương, chiều do tính chất quyết định |
| Ngày chi tiêu, ngày thu/chi thực tế | Phân biệt thời điểm chi tiêu và thời điểm tiền mặt | Chi tiêu tiền mặt thông thường có thể trùng nhau; thẻ tín dụng v.v. thì tách riêng |
| Tài khoản chi và tài khoản nhận | Cập nhật số dư, nhận diện chuyển khoản nội bộ | Có thể có giá trị mặc định, cho phép sửa |
| Danh mục cấp 1 và danh mục con | Tổng hợp theo cấu trúc bảng cũ, tạo phân tích chi tiêu | Tự động gợi ý, khi không chắc thì chờ xác nhận |
| Phần bản thân chịu và phần người khác chịu | Thanh toán chung, trả hộ và hoàn ứng | Chỉ bổ sung với sự kiện đặc biệt |
| Bản ghi liên kết và số dư chưa tất toán | Hoàn tiền, vay/trả, quyết toán thẻ tín dụng | Cần cho sự kiện đặc biệt, cố gắng liên kết tự động |
| Trạng thái thực tế hoặc kế hoạch | Ngăn dự báo đi vào số dư thật | Lưu rõ ràng, không được tính lẫn |

Đây là các khái niệm dữ liệu cần thiết để tạo ra kết quả đúng, không có nghĩa là mỗi lần nhập đều phải điền cả bảng. Nhiệm vụ của thiết kế sản phẩm là dùng giá trị mặc định và lối vào theo từng loại sự kiện để giấu các trường ít dùng vào đúng những tình huống cần đến chúng.

## **7.3 Quan hệ giữa ghi chép, tổng hợp và giao diện**

Sự kiện gốc và các biến động tài khoản liên kết với nó tạo thành danh sách chi tiết có thể truy vết; danh sách chi tiết theo quy tắc thống nhất tạo ra kết quả chi tiêu, dòng tiền và công nợ; báo cáo tổng hợp theo tuần/tháng dựa trên các kết quả này. Sau khi người dùng sửa một bản ghi, mọi giao diện liên quan đều phải cập nhật theo.

Ngân sách, kế hoạch hóa đơn và tỷ giá là các đầu vào khác. Chúng có thể tham gia so sánh và dự báo, nhưng không được ghi đè lên giao dịch nguyên tệ đã phát sinh. Bảng và biểu đồ hằng tháng được tạo từ danh sách chi tiết, không nên bắt người dùng điền tay lại tổng của cùng một tháng.

# **8. Dữ liệu nên được trình bày như thế nào**

## **8.1 Trang chủ: lối vào ghi chép và tình hình hiện tại**

Trang chủ trước hết cung cấp ghi chép nhanh, sau đó hiển thị một ít thông tin như tổng tiền mặt hiện tại, hóa đơn sắp đến hạn, số lượng bản ghi chờ xác nhận. Số dư phải kèm ngày và loại tiền. Thu nhập chưa về, tiền cọc có thể hoàn lại và tiền cho mượn không được trộn vào "tiền mặt có thể thanh toán hiện tại".

## **8.2 Bảng Cash Flow hằng tháng: giữ thói quen đọc của bảng cũ**

Đề xuất dùng tháng làm cột, giữ thứ tự hàng như sau: số dư tiền mặt đầu kỳ; thu nhập thực tế chia theo nguồn; các dòng tiền vào khác như đi vay, thu hồi khoản cho vay, nhận lại tiền cọc; các khoản chi đã trả chia theo mục đích; các dòng tiền ra khác như trả gốc thẻ tín dụng, cho vay (gốc), trả gốc khoản vay, đóng tiền cọc; dòng tiền thuần; số dư tiền mặt cuối kỳ.

Các khoản như mua đồ ăn bằng tiền mặt, tiền nhà đã được liệt kê trong các khoản chi đã trả thì không được liệt kê lại trong dòng tiền ra khác. Số tiền mua bằng thẻ tín dụng trong tháng nhưng chưa thanh toán chỉ đi vào báo cáo chi tiêu và nợ phải trả, không cộng thẳng vào dòng tiền ra ngân hàng của tháng đó.

Cấu trúc tổng thu A trừ tổng chi B của bảng gốc dễ hiểu khi mọi khoản thu chi đều đơn giản và được thu/chi ngay. Khi mở rộng sang vay mượn, trả hộ và thẻ tín dụng, cần hiển thị các tổng phụ và cách tính rõ ràng hơn, đồng thời giữ logic cốt lõi của kết chuyển.

## **8.3 Bảng ngân sách và chi tiêu**

Theo các danh mục cấp 1 của bảng cũ, hiển thị ngân sách, chi tiêu thực tế, chênh lệch và tỷ lệ sử dụng; sinh hoạt phí hỗ trợ mở rộng xem danh mục con. Khi ngân sách bằng 0 mà thực tế có chi, hiển thị "chưa đặt ngân sách nhưng đã chi", không tạo ra tỷ lệ phần trăm vô nghĩa.

So sánh ngân sách dùng chi tiêu do bản thân chịu, không dùng toàn bộ dòng tiền ra bao gồm cả cho vay, tiền cọc và trả gốc thẻ. Nếu muốn quản lý cả áp lực thanh toán, có thể lập riêng kế hoạch chi trả tiền mặt, không dùng lẫn với ngân sách chi tiêu.

## **8.4 Xu hướng chi tiêu và tra cứu**

Biểu đồ nên trả lời các câu hỏi cụ thể, ví dụ tỷ trọng các loại chi, biến động theo tuần, biến động danh mục con của sinh hoạt phí và các khoản chi lớn đơn lẻ. Bấm vào một giá trị tổng hợp có thể truy ngược về các bản ghi chi tiết cấu thành nó.

Khi tháng này chưa kết thúc, ưu tiên so sánh với cùng khoảng ngày của tháng trước; nếu so với cả tháng trước thì phải ghi rõ khoảng thời gian. Chi ăn uống tăng không hẳn là do thói quen thay đổi, cũng có thể do đi du lịch, tụ tập hoặc ghi bù tập trung sau khi bị sót; hệ thống nên trình bày sự thật trước.

## **8.5 Tài sản – nợ phải trả và công nợ**

Tài sản liệt kê riêng tiền mặt, khoản phải thu, tiền cọc và các tài sản khác cần đưa vào; nợ phải trả liệt kê riêng dư nợ thẻ tín dụng chưa trả và các khoản vay khác; cuối cùng hiển thị tài sản ròng. Trên bảng phải ghi rõ thời điểm thống kê, tránh cộng số dư tại một thời điểm với thu nhập của cả tháng.

Danh sách công nợ nên hỗ trợ xem theo đối tượng: đã cho mượn, đã trả hộ, đã thu hồi và chưa tất toán. Khi được trả một phần thì chỉ giảm phần tương ứng, không đánh dấu cả khoản là đã tất toán.

## **8.6 Lịch tiền mặt tương lai**

Hiển thị số dư lũy tiến theo ngày dự kiến nhận tiền và ngày thanh toán, làm nổi bật số dư dự kiến thấp nhất và những ngày có thể thiếu tiền. Mọi dự báo phải được phân biệt với ghi chép thực tế, cho phép người dùng sửa việc thu nhập đã về hay chưa, cũng như số tiền và ngày của hóa đơn.

# **9. Dùng một ví dụ hoàn chỉnh để kiểm tra mức độ hiểu**

Dưới đây là tình huống giả định với cùng một loại tiền, toàn bộ số tiền tính bằng won. Đầu kỳ tiền mặt ngân hàng là 1.000.000, không có tài sản và nợ phải trả nào khác.

| Sự kiện | Biến động tiền mặt ngân hàng | Biến động chi tiêu bản thân | Biến động tài sản – nợ phải trả |
| :---- | :---- | :---- | :---- |
| Nhận lương 1.500.000 | +1.500.000 | 0 | Tài sản ròng tăng 1.500.000 |
| Trả tiền nhà 350.000 | −350.000 | +350.000 | Tài sản ròng giảm 350.000 |
| Mua đồ ăn bằng thẻ tín dụng 100.000 | 0 | +100.000 | Nợ thẻ tăng 100.000 |
| Trả hộ bạn 30.000 | −30.000 | 0 | Khoản phải thu tăng 30.000 |
| Bạn trả lại 20.000 | +20.000 | 0 | Khoản phải thu giảm 20.000 |
| Trả gốc thẻ tín dụng 60.000 | −60.000 | 0 | Nợ thẻ giảm 60.000 |

Dòng tiền vào thực tế = 1.500.000 + 20.000 = 1.520.000.

Dòng tiền ra thực tế = 350.000 + 30.000 + 60.000 = 440.000.

Dòng tiền thuần trong kỳ = 1.080.000; tiền mặt ngân hàng cuối kỳ = 1.000.000 + 1.080.000 = 2.080.000.

Chi tiêu bản thân = 350.000 + 100.000 = 450.000; khoản phải thu còn lại = 10.000; nợ thẻ còn lại = 40.000.

Tài sản ròng cuối kỳ = 2.080.000 + 10.000 − 40.000 = 2.050.000.

Ví dụ này cho thấy tiền mặt cuối kỳ 2.080.000 và tài sản ròng cuối kỳ 2.050.000 có thể khác nhau. Lương trừ chi tiêu cá nhân bằng 1.050.000, cũng khác với dòng tiền thuần trong kỳ là 1.080.000. Chênh lệch đến từ khoản trả hộ và chi tiêu thẻ tín dụng chưa tất toán, không nhất thiết là do tính sai.

# **10. Dự án có thể triển khai theo giai đoạn như thế nào**

## **10.1 Trước khi phát triển: thống nhất quy tắc trước**

Trước hết xác định phạm vi tài khoản, danh mục cấp 1, quy tắc thẻ tín dụng, cách phân bổ hoàn tiền, cách xử lý loại tiền và nơi lưu dữ liệu. Dùng một số ít tình huống giả định như chi tiêu thông thường, vay/trả, thanh toán chung, hoàn tiền khác tháng để tính tay ra kết quả mong đợi, làm căn cứ chung cho việc phát triển sau này.

## **10.2 Giai đoạn 1: xây dựng vòng khép kín ghi chép cá nhân đáng tin cậy**

Đề xuất hoàn thành trước: nhập liệu đơn giản và chỉnh sửa thủ công, danh sách chi tiết thống nhất, tính chất thu chi rõ ràng, số dư đầu kỳ của tài khoản, kết chuyển tiền mặt thật, phân tích chi tiêu cơ bản, thống kê tách riêng theo nguyên tệ, và sao lưu – khôi phục. Nếu tạm thời chưa hỗ trợ thẻ tín dụng và trả hộ, phải giới hạn rõ phạm vi sử dụng, không được hiển thị số dư không đầy đủ như thể là tình hình tài chính đầy đủ.

Giai đoạn 1 không cần đồng thời có kết nối ngân hàng tự động, nhận diện hóa đơn hay phân tích thông minh phức tạp. Ưu tiên kiểm chứng xem người dùng có duy trì ghi chép được không, và ghi chép có đối chiếu được với số dư thực tế không.

## **10.3 Giai đoạn 2: ngân sách, hóa đơn và dự báo**

Bổ sung so sánh ngân sách, hóa đơn định kỳ, thu nhập chờ về, tất toán từng phần công nợ và lịch số dư tương lai. Sau đó thảo luận về quy đổi tài sản nhiều loại tiền, để dành tiết kiệm và đồng bộ đa thiết bị.

## **10.4 Mở rộng về sau: quyết định dựa trên việc sử dụng thực tế**

Nhập bằng ảnh hoặc giọng nói, nhập sao kê/hóa đơn, kết nối ngân hàng, nhắc nhở tự động và sổ chi tiêu chung có thể là các lựa chọn về sau. Mỗi mở rộng đều phải xác định rõ cách khớp với bản ghi đã có, cách chống trùng lặp, và khi sai thì người dùng sửa thế nào.

## **10.5 Lưu trữ dữ liệu và quyền riêng tư là quyết định kiến trúc**

Lưu cục bộ trên trình duyệt: triển khai nhẹ, nhưng xóa dữ liệu trình duyệt, hỏng thiết bị hoặc đổi trình duyệt có thể làm mất ghi chép, nên cần chức năng xuất và khôi phục đáng tin cậy; điện thoại và máy tính mặc định không tự đồng bộ.

Lưu trên đám mây: có thể hỗ trợ đăng nhập và đa thiết bị, nhưng phải xác định rõ quyền sở hữu tài khoản, quyền truy cập dữ liệu, sao lưu, quy tắc xóa và di chuyển dữ liệu. Bảo vệ quyền riêng tư không thể chỉ dựa vào đường link khó đoán. Bạn bè tham gia phát triển hoặc thảo luận không có nghĩa là tự động được quyền truy cập sổ sách thật; khi demo ưu tiên dùng dữ liệu giả định.

# **11. Bạn bè có thể tham gia dự án như thế nào**

| Nội dung tham gia | Việc có thể cùng làm | Kết quả cụ thể |
| :---- | :---- | :---- |
| Hiểu yêu cầu | Thảo luận thông tin nào hữu ích nhất, thao tác ghi chép nào quá phiền | Các tình huống sử dụng cốt lõi và thứ tự ưu tiên |
| Định nghĩa quy tắc | Cùng tính các ví dụ như thẻ tín dụng, trả hộ, hoàn tiền | Cách tính phân loại và kết quả mong đợi |
| Thiết kế trải nghiệm | Vẽ luồng nhập, xác nhận, sửa và xem báo cáo | Bản phác thảo giao diện đơn giản và mô tả tương tác |
| Triển khai kỹ thuật | Sau khi quy tắc rõ ràng, thảo luận về lưu trữ dữ liệu, đồng bộ và cách triển khai | Phiên bản chạy được và tài liệu bàn giao |
| Dùng thử thực tế | Dùng sổ sách giả định hoặc dữ liệu được từng người cho phép để kiểm tra kết quả | Danh sách vấn đề và danh sách cải tiến |

Một người có thể kiêm nhiều vai trò, phân công cụ thể do những người tham gia thương lượng. Kể cả bạn bè không viết code cũng có thể tham gia công việc cốt lõi qua việc kiểm tra ví dụ, thiết kế phân loại và phản hồi khi dùng thử.

## **11.1 Những điều nên làm rõ trong lần trao đổi đầu tiên**

1. Công cụ này chỉ cho người khởi xướng dùng, hay sau này muốn mỗi người bạn đều có thể quản lý sổ riêng của mình? Cùng phát triển và cùng xem sổ sách là hai chuyện khác nhau.
2. Phiên bản đầu đưa vào những tài khoản tiền mặt và thẻ tín dụng nào? Bắt đầu từ ngày nào, ai đối chiếu số dư đầu kỳ?
3. Sáu danh mục chi của bảng cũ được giữ lại thế nào, sinh hoạt phí gồm những gì, có thêm danh mục y tế hay danh mục khác không?
4. Trong thẻ tín dụng, vay/trả, trả hộ và hoàn tiền, những gì bắt buộc phải hỗ trợ chính xác ngay ở phiên bản đầu?
5. Có cần ghi cả won và nhân dân tệ không? Quy đổi tổng thể dùng loại tiền nào, tỷ giá lấy như thế nào?
6. Dữ liệu lưu cục bộ hay trên đám mây? Đa thiết bị có phải là điều kiện bắt buộc của phiên bản đầu không?
7. Ai xác nhận quy tắc tài chính, ai thiết kế giao diện, ai triển khai, ai kiểm tính; khi có bất đồng thì ghi lại quyết định như thế nào?

## **11.2 Cùng đánh giá phiên bản đầu có đạt yêu cầu không**

| Điểm kiểm tra | Điều kiện đạt có thể quan sát trực tiếp |
| :---- | :---- |
| Nhập liệu tiện lợi | Điện thoại nhập được số tiền và ghi chú, giao dịch thường gặp không phải chép lại nhiều lần |
| Ghi chép sửa được | Danh mục, ngày, tài khoản và số tiền đều sửa được, các kết quả liên quan cập nhật đồng bộ |
| Con số đáng tin | Tiền mặt, chi tiêu, phải thu và nợ phải trả trong ví dụ đều đối chiếu khớp từng phần |
| Không thống kê trùng | Chuyển khoản không làm tăng tổng chi tiêu, gốc thẻ tín dụng không bị tính chi tiêu hai lần, thu lại tiền trả hộ không tính là thu nhập kiếm được |
| Kết chuyển liên tục | Cùng loại tiền, cùng phạm vi tài khoản thì cuối kỳ trước và đầu kỳ sau khớp nhau |
| Tách kế hoạch và thực tế | Khoản dự kiến về không làm tăng sớm số dư thực tế; khi đã phát sinh thì không bị tính trùng |
| Dữ liệu mang đi được | Bản ghi xuất ra khôi phục được, nhập lại nhiều lần không bị ghi trùng |
| Ranh giới minh bạch | Sự kiện chưa hỗ trợ, bản ghi chưa xác nhận và cách tính thống kê đều có chú thích rõ ràng |

# **12. Phần giới thiệu dự án có thể gửi thẳng cho bạn bè**

Mình muốn cùng làm một công cụ Cash Flow cá nhân. Bình thường sau khi tiêu tiền, có thể ghi một khoản trên điện thoại theo cách rất đơn giản; khi cần xem, nó có thể tự động hiển thị ngân sách, chi tiêu theo tuần và theo tháng, dòng tiền, kết chuyển số dư, cùng tài sản và nợ phải trả, theo cấu trúc trong bảng tính cũ của mình.

Cốt lõi của dự án là để cùng một bản ghi được dùng đúng ở các trang khác nhau. Ví dụ chi tiêu bằng thẻ tín dụng phải được tính vào phân tích chi tiêu, còn khi trả nợ thẻ phải phản ánh việc số dư ngân hàng giảm; trả hộ bạn thì phải ghi khoản phải thu, khi thu lại không được tính là thu nhập mới của mình. Chúng ta cần làm rõ các quy tắc này trước, rồi mới quyết định phát triển như thế nào.

Mình mong bạn cùng thảo luận trước về danh mục, cách ghi chép và báo cáo, giúp xác định những vấn đề mà phiên bản đầu cần giải quyết nhất. Sau đó, tùy thế mạnh của mỗi người, có thể tham gia thiết kế giao diện, triển khai kỹ thuật hoặc dùng thử – kiểm tra. File Excel cũ có thể làm tài liệu tham khảo chung để hiểu cấu trúc báo cáo; trước khi phát triển thật thì dùng các tình huống giả định để tính thử.

# **Phụ lục: Thuật ngữ, nguồn và ghi chú**

| Tiếng Việt | Tiếng Trung | Tiếng Anh | Tiếng Hàn | Ý nghĩa trong dự án này |
| :---- | :---- | :---- | :---- | :---- |
| Dòng tiền | 现金流 | Cash flow | 현금흐름 | Dòng tiền thực tế vào ra trong kỳ và thời điểm của nó |
| Ngân sách | 预算 | Budget | 예산 | Số tiền kế hoạch đặt ra trước |
| Kết chuyển | 结转 | Carryforward | 이월 | Số dư cuối kỳ chuyển tiếp sang kỳ sau |
| Tài sản | 资产 | Assets | 자산 | Các nguồn lực được quản lý như tiền mặt, khoản phải thu, tiền cọc |
| Nợ phải trả | 负债 | Liabilities | 부채 | Các khoản phải trả như dư nợ thẻ tín dụng, tiền vay |
| Tài sản ròng | 净资产 | Net worth | 순자산 | Tài sản trừ nợ phải trả tại cùng một thời điểm |
| Khoản phải thu | 应收款 | Receivables | 미수금 | Thù lao, tiền cho vay hoặc tiền trả hộ đang chờ thu hồi |
| Đối chiếu tài khoản | 账户核对 | Reconciliation | 잔액 대조 | So sánh số dư trên ghi chép với số dư thực tế và giải thích chênh lệch |

Tài liệu do người dùng cung cấp: cash flow.xlsx, Sheet1. Dùng cho phần mô tả các module, danh mục gốc và cấu trúc trình bày của bảng cũ ở mục 3. Tài liệu này không coi các số giữ chỗ, các khoản công nợ chưa được giải thích hay tỷ giá trong bảng cũ là dữ liệu đã xác minh, cũng không phải là bản kiểm tra toàn bộ công thức của workbook gốc.

Nguồn 1: Consumer Financial Protection Bureau (Cục Bảo vệ Tài chính Người tiêu dùng Hoa Kỳ), An essential guide to building an emergency fund, phần Manage your cash flow. Dùng để giải thích chiều thời gian thu/chi của dòng tiền.

[https://www.consumerfinance.gov/an-essential-guide-to-building-an-emergency-fund/](https://www.consumerfinance.gov/an-essential-guide-to-building-an-emergency-fund/)

Nguồn 2: IFRS Foundation, IAS 7 Statement of Cash Flows, phần About. Dùng làm bối cảnh cho khái niệm cơ bản về dòng tiền và cách phân loại hoạt động kinh doanh, đầu tư, tài chính của doanh nghiệp.

[https://www.ifrs.org/issued-standards/list-of-standards/ias-7-statement-of-cash-flows/](https://www.ifrs.org/issued-standards/list-of-standards/ias-7-statement-of-cash-flows/)

Ngày truy cập: 21/12/2026. Các danh mục, trường dữ liệu, ví dụ, giao diện và phương án theo giai đoạn dành cho cá nhân là đề xuất thiết kế dự án dựa trên nhu cầu của người dùng; cách tính trong ghi chép cá nhân liên quan cần được những người tham gia cùng xác nhận.
