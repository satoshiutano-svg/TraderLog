//+------------------------------------------------------------------+
//|  TraderLogSync.mq5                                               |
//|  Local-only MT5 -> TraderLog deal spool. No network, no DLLs.    |
//|                                                                  |
//|  Attach to any chart of the account you want to journal.        |
//|  It appends every new trade deal (entry + exit, in UTC) to       |
//|    Common\Files\TraderLog\deals_<login>.csv                      |
//|  Point TraderLog's "MT5 Sync" folder at that file's folder       |
//|  (or copy the CSV into TraderLog's sync folder).                 |
//+------------------------------------------------------------------+
#property copyright "TraderLog"
#property link      ""
#property version   "1.00"
#property strict
#property description "Spools MT5 deals (UTC) to a local CSV that TraderLog can sync. No network access."

input bool   InpCommonFolder   = true;       // Write to Common\Files (shared with other terminals)
input string InpSubFolder      = "TraderLog";// Sub-folder inside Files / Common\Files
input string InpFileName       = "";         // File name (empty = deals_<account login>.csv)
input int    InpBackfillDays   = 0;          // Backfill days on attach (0 = all available history)
input bool   InpWriteHeader    = true;       // Write the CSV header when the file is new
input bool   InpLogWrites      = false;      // Print a log line for every appended deal

string   g_file             = "";
int      g_flags            = 0;
long     g_last_ticket      = -1;
datetime g_history_from     = 0;
int      g_server_offset    = 0;
datetime g_last_offset_sync = 0;
datetime g_last_tick_sync   = 0;

//+------------------------------------------------------------------+
int OnInit()
{
   g_flags = InpCommonFolder ? FILE_COMMON : 0;

   string sub = InpSubFolder;
   StringTrimLeft(sub);
   StringTrimRight(sub);
   if(sub != "")
      FolderCreate(sub, g_flags);

   string name = InpFileName;
   StringTrimLeft(name);
   StringTrimRight(name);
   if(name == "")
      name = "deals_" + IntegerToString((long)AccountInfoInteger(ACCOUNT_LOGIN)) + ".csv";

   g_file = (sub != "" ? sub + "\\" + name : name);
   RefreshServerOffset();

   g_last_ticket = ReadLastTicket();
   if(g_last_ticket < 0)
   {
      g_last_ticket = 0;
      if(InpWriteHeader)
         WriteLine("ticket,position_id,time_utc,type,entry,symbol,volume,price,profit,commission,swap,fee,sl,tp,magic,comment");
   }

   if(InpBackfillDays > 0)
      g_history_from = TimeTradeServer() - (datetime)InpBackfillDays * 86400;
   else
      g_history_from = 0;

   SyncDeals();
   EventSetTimer(2);
   return INIT_SUCCEEDED;
}

//+------------------------------------------------------------------+
void OnDeinit(const int reason)
{
   EventKillTimer();
   if(InpLogWrites)
      Print("TraderLogSync stopped (", reason, "). File: ", g_file);
}

//+------------------------------------------------------------------+
void RefreshServerOffset()
{
   // Deals are stamped in broker server time. Convert to UTC using the
   // terminal's own estimate of server-vs-GMT offset.
   int off = (int)(TimeTradeServer() - TimeGMT());
   // Keep offset within +-14h to reject obviously bogus values.
   if(off > -50400 && off < 50400)
      g_server_offset = off;
   g_last_offset_sync = TimeLocal();
}

//+------------------------------------------------------------------+
string FormatUtc(long server_seconds)
{
   long utc = server_seconds - (long)g_server_offset;
   MqlDateTime t;
   TimeToStruct((datetime)utc, t);
   return StringFormat("%04d.%02d.%02d %02d:%02d:%02d",
                       t.year, t.mon, t.day, t.hour, t.min, t.sec);
}

//+------------------------------------------------------------------+
string CleanField(string s)
{
   StringReplace(s, "\r", " ");
   StringReplace(s, "\n", " ");
   StringReplace(s, ",", " ");
   StringReplace(s, "\"", "'");
   StringTrimLeft(s);
   StringTrimRight(s);
   return s;
}

//+------------------------------------------------------------------+
string DealLine(ulong ticket, datetime server_time)
{
   long   pos_id  = (long)HistoryDealGetInteger(ticket, DEAL_POSITION_ID);
   int    dtype   = (int)HistoryDealGetInteger(ticket, DEAL_TYPE);
   int    entry   = (int)HistoryDealGetInteger(ticket, DEAL_ENTRY);
   long   magic   = (long)HistoryDealGetInteger(ticket, DEAL_MAGIC);
   string symbol  = HistoryDealGetString(ticket, DEAL_SYMBOL);
   string comment = CleanField(HistoryDealGetString(ticket, DEAL_COMMENT));
   double volume  = HistoryDealGetDouble(ticket, DEAL_VOLUME);
   double price   = HistoryDealGetDouble(ticket, DEAL_PRICE);
   double profit  = HistoryDealGetDouble(ticket, DEAL_PROFIT);
   double comm    = HistoryDealGetDouble(ticket, DEAL_COMMISSION);
   double swap    = HistoryDealGetDouble(ticket, DEAL_SWAP);
   double fee     = HistoryDealGetDouble(ticket, DEAL_FEE);

   string t = (dtype == DEAL_TYPE_BUY) ? "buy" : "sell";
   string e = "in";
   switch(entry)
   {
      case DEAL_ENTRY_IN:     e = "in";     break;
      case DEAL_ENTRY_OUT:    e = "out";    break;
      case DEAL_ENTRY_INOUT:  e = "inout";  break;
      case DEAL_ENTRY_OUT_BY: e = "out_by"; break;
      default:                return "";
   }
   string line = "";
   line += IntegerToString((long)ticket) + ",";
   line += IntegerToString(pos_id) + ",";
   line += FormatUtc((long)server_time) + ",";
   line += t + ",";
   line += e + ",";
   line += CleanField(symbol) + ",";
   line += DoubleToString(volume, 2) + ",";
   line += DoubleToString(price, (int)SymbolInfoInteger(symbol, SYMBOL_DIGITS) > 0 ? (int)SymbolInfoInteger(symbol, SYMBOL_DIGITS) : (int)_Digits) + ",";
   line += DoubleToString(profit, 2) + ",";
   line += DoubleToString(comm, 2) + ",";
   line += DoubleToString(swap, 2) + ",";
   line += DoubleToString(fee, 2) + ",";
   line += "0,0,"; // SL/TP are position attributes; TraderLog reads them from statements if needed.
   line += IntegerToString(magic) + ",";
   line += comment;
   return line;
}

//+------------------------------------------------------------------+
long ReadLastTicket()
{
   int fh = FileOpen(g_file, FILE_READ | FILE_TXT | FILE_ANSI | FILE_SHARE_READ | FILE_SHARE_WRITE | g_flags);
   if(fh == INVALID_HANDLE)
      return -1;
   long last = -1;
   bool any = false;
   while(!FileIsEnding(fh))
   {
      string line = FileReadString(fh);
      StringTrimLeft(line);
      StringTrimRight(line);
      if(line == "")
         continue;
      any = true;
      if(StringGetCharacter(line, 0) == '#' || StringFind(line, "ticket") == 0)
         continue;
      int comma = StringFind(line, ",");
      if(comma <= 0)
         continue;
      long t = (long)StringToInteger(StringSubstr(line, 0, comma));
      if(t > last)
         last = t;
   }
   FileClose(fh);
   if(!any)
      return -1;
   // Header-only file: keep it (do not write a second header), resume from 0.
   return last < 0 ? 0 : last;
}

//+------------------------------------------------------------------+
bool WriteLine(string line)
{
   int fh = FileOpen(g_file, FILE_READ | FILE_WRITE | FILE_TXT | FILE_ANSI | FILE_SHARE_READ | FILE_SHARE_WRITE | g_flags);
   if(fh == INVALID_HANDLE)
   {
      Print("TraderLogSync: cannot open ", g_file, " error ", GetLastError());
      return false;
   }
   FileSeek(fh, 0, SEEK_END);
   FileWriteString(fh, line + "\r\n");
   FileClose(fh);
   return true;
}

//+------------------------------------------------------------------+
void SyncDeals()
{
   if(g_file == "")
      return;
   datetime to = TimeTradeServer() + 86400;
   if(!HistorySelect(g_history_from, to))
      return;
   int total = HistoryDealsTotal();
   if(total <= 0)
      return;

   string batch = "";
   int added = 0;
   long max_ticket = g_last_ticket;
   for(int i = 0; i < total; i++)
   {
      ulong ticket = HistoryDealGetTicket(i);
      if(ticket == 0)
         continue;
      if((long)ticket <= g_last_ticket)
         continue;
      // Never move past the current ticket until the batch is on disk.
      int dtype = (int)HistoryDealGetInteger(ticket, DEAL_TYPE);
      if(dtype != DEAL_TYPE_BUY && dtype != DEAL_TYPE_SELL)
      {
         if(ticket > (ulong)max_ticket)
            max_ticket = (long)ticket;
         continue;
      }
      int entry = (int)HistoryDealGetInteger(ticket, DEAL_ENTRY);
      if(entry != DEAL_ENTRY_IN && entry != DEAL_ENTRY_OUT && entry != DEAL_ENTRY_INOUT && entry != DEAL_ENTRY_OUT_BY)
      {
         if(ticket > (ulong)max_ticket)
            max_ticket = (long)ticket;
         continue;
      }
      datetime dtime = (datetime)HistoryDealGetInteger(ticket, DEAL_TIME);
      string line = DealLine(ticket, dtime);
      if(line == "")
         continue;
      batch += line + "\r\n";
      added++;
      if(ticket > (ulong)max_ticket)
         max_ticket = (long)ticket;
   }

   if(added == 0)
   {
      g_last_ticket = max_ticket;
      return;
   }
   int fh = FileOpen(g_file, FILE_READ | FILE_WRITE | FILE_TXT | FILE_ANSI | FILE_SHARE_READ | FILE_SHARE_WRITE | g_flags);
   if(fh == INVALID_HANDLE)
   {
      Print("TraderLogSync: cannot open ", g_file, " for append, error ", GetLastError());
      return;
   }
   FileSeek(fh, 0, SEEK_END);
   FileWriteString(fh, batch);
   FileClose(fh);
   g_last_ticket = max_ticket;
   if(InpLogWrites)
      Print("TraderLogSync: wrote ", added, " deal(s) to ", g_file);
}

//+------------------------------------------------------------------+
void OnTick()
{
   if(TimeLocal() - g_last_offset_sync >= 300)
      RefreshServerOffset();
   if(TimeCurrent() - g_last_tick_sync >= 5)
   {
      g_last_tick_sync = TimeCurrent();
      SyncDeals();
   }
}

//+------------------------------------------------------------------+
void OnTradeTransaction(const MqlTradeTransaction &trans,
                        const MqlTradeRequest &request,
                        const MqlTradeResult &result)
{
   if(trans.type == TRADE_TRANSACTION_DEAL_ADD)
      SyncDeals();
}

//+------------------------------------------------------------------+
void OnTimer()
{
   SyncDeals();
}
//+------------------------------------------------------------------+
